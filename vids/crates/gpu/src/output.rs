//! Relire une image composée : octets pour l'encodeur, ou pixels pour une vignette et les mesures.

use std::sync::Arc;
use std::sync::atomic::{AtomicU8, Ordering};

use crate::GpuError;
use crate::compose::Compositor;
use crate::device::{Mix, Pass, Tex};

/// Relecture en cours : la carte travaille pendant qu'on prépare la suite.
pub struct Reading {
    parts: Vec<Part>,
}

struct Part {
    buffer: wgpu::Buffer,
    stride: u32,
    row: u32,
    height: u32,
    /// 0 : en cours, 1 : prêt, 2 : raté.
    state: Arc<AtomicU8>,
}

/// Lumière et couleur, lignes contiguës.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct PlanesData {
    pub y: Vec<u8>,
    pub y_stride: usize,
    pub uv: Vec<u8>,
    pub uv_stride: usize,
}

impl Compositor {
    fn copy_out(&mut self, tex: &Tex, texel: u32) -> Part {
        let row = tex.width * texel;
        let align = wgpu::COPY_BYTES_PER_ROW_ALIGNMENT;
        let stride = row.div_ceil(align) * align;
        let size = u64::from(stride) * u64::from(tex.height);
        let buffer = match self.buffers.iter().position(|b| b.size() == size) {
            Some(i) => self.buffers.swap_remove(i),
            None => self.gpu.device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("relecture"),
                size,
                usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
                mapped_at_creation: false,
            }),
        };
        self.gpu.encoder().copy_texture_to_buffer(
            tex.texture.as_image_copy(),
            wgpu::TexelCopyBufferInfo {
                buffer: &buffer,
                layout: wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(stride),
                    rows_per_image: Some(tex.height),
                },
            },
            wgpu::Extent3d { width: tex.width, height: tex.height, depth_or_array_layers: 1 },
        );
        Part { buffer, stride, row, height: tex.height, state: Arc::new(AtomicU8::new(0)) }
    }

    fn start(&mut self, parts: Vec<Part>) -> Reading {
        self.gpu.flush();
        for p in &parts {
            let state = p.state.clone();
            p.buffer.slice(..).map_async(wgpu::MapMode::Read, move |r| {
                state.store(if r.is_ok() { 1 } else { 2 }, Ordering::Release);
            });
        }
        Reading { parts }
    }

    fn sheet(
        &mut self,
        from: &Tex,
        shader: &'static str,
        size: (u32, u32),
        format: wgpu::TextureFormat,
        params: &[f32],
    ) -> Arc<Tex> {
        let to = self.gpu.texture(size.0, size.1, format);
        self.gpu.pass(&Pass {
            shader,
            to: &to.view,
            format,
            clear: true,
            mix: Mix::Replace,
            inputs: [Some(&from.view), None, None],
            cube: None,
            params,
        });
        to
    }

    /// Prépare une image pour l'encodeur. `half` : couleur en 4:2:0, sinon 4:2:2. `deep` : dix bits.
    pub fn read_planes(&mut self, tex: &Tex, half: bool, deep: bool) -> Reading {
        use wgpu::TextureFormat as F;
        let (w, h) = (tex.width, tex.height);
        let (a, b, y, uv) = if deep {
            (F::R16Uint, F::Rg16Uint, "fs_y10", "fs_uv10")
        } else {
            (F::R8Unorm, F::Rg8Unorm, "fs_y8", "fs_uv8")
        };
        let light = self.sheet(tex, y, (w, h), a, &[]);
        let color =
            self.sheet(tex, uv, (w / 2, if half { h / 2 } else { h }), b, &[0.0, 0.0, f32::from(u8::from(half))]);
        let k = if deep { 2 } else { 1 };
        let parts = vec![self.copy_out(&light, k), self.copy_out(&color, k * 2)];
        self.start(parts)
    }

    /// Prépare une image en RGBA 8 bits, réduite si besoin.
    pub fn read_rgba(&mut self, tex: &Tex, width: u32, height: u32) -> Reading {
        let mut now = None;
        let (mut w, mut h) = (tex.width, tex.height);
        // De moitié en moitié : une vignette n'oublie aucun pixel.
        while w / 2 >= width && h / 2 >= height {
            (w, h) = (w / 2, h / 2);
            let small = self.gpu.work(w, h);
            self.run_into(&small, "fs_copy", [Some(now.as_deref().unwrap_or(tex)), None, None], &[]);
            now = Some(small);
        }
        let t =
            self.sheet(now.as_deref().unwrap_or(tex), "fs_rgba", (width, height), wgpu::TextureFormat::Rgba8Unorm, &[]);
        let part = self.copy_out(&t, 4);
        self.start(vec![part])
    }

    fn collect(&mut self, r: Reading, mut each: impl FnMut(usize, Vec<u8>, usize)) -> Result<(), GpuError> {
        for (i, p) in r.parts.into_iter().enumerate() {
            while p.state.load(Ordering::Acquire) == 0 {
                self.gpu
                    .device
                    .poll(wgpu::PollType::wait_indefinitely())
                    .map_err(|e| GpuError::Readback(e.to_string()))?;
                if p.state.load(Ordering::Acquire) == 0 && self.gpu.lost() {
                    return Err(GpuError::Lost);
                }
            }
            if p.state.load(Ordering::Acquire) != 1 {
                self.gpu.outcome()?;
                return Err(GpuError::Readback("mémoire indisponible".into()));
            }
            let mut out = Vec::with_capacity(p.row as usize * p.height as usize);
            {
                let map = p.buffer.slice(..).get_mapped_range().map_err(|e| GpuError::Readback(e.to_string()))?;
                for line in map.chunks_exact(p.stride as usize) {
                    out.extend_from_slice(line.get(..p.row as usize).unwrap_or(&[]));
                }
            }
            p.buffer.unmap();
            if self.buffers.len() < 12 {
                self.buffers.push(p.buffer);
            }
            each(i, out, p.row as usize);
        }
        self.gpu.outcome()
    }

    pub fn finish_planes(&mut self, r: Reading) -> Result<PlanesData, GpuError> {
        let mut out = PlanesData::default();
        self.collect(r, |i, data, stride| {
            if i == 0 { (out.y, out.y_stride) = (data, stride) } else { (out.uv, out.uv_stride) = (data, stride) }
        })?;
        Ok(out)
    }

    pub fn finish_rgba(&mut self, r: Reading) -> Result<Vec<u8>, GpuError> {
        let mut out = vec![];
        self.collect(r, |_, data, _| out = data)?;
        Ok(out)
    }

    pub fn rgba(&mut self, tex: &Tex) -> Result<Vec<u8>, GpuError> {
        let r = self.read_rgba(tex, tex.width, tex.height);
        self.finish_rgba(r)
    }
}
