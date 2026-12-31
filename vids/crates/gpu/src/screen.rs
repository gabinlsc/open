//! Afficher une image composée dans une fenêtre native, avec les poignées de l'interface par-dessus.

use crate::GpuError;
use crate::compose::Compositor;
use crate::device::{Gpu, Mix, Pass, Tex, WindowTarget};

/// Où et comment montrer l'image, en pixels de la fenêtre.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct View {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
    /// Gris neutre autour de l'image.
    pub around: [f32; 3],
}

/// Trait à bouts ronds ; un point si les deux bouts se confondent.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Stroke {
    pub a: (f64, f64),
    pub b: (f64, f64),
    pub width: f64,
    pub color: [f32; 4],
}

impl View {
    /// Image entière, centrée, avec une marge.
    pub fn fit(window: (u32, u32), picture: (u32, u32), margin: f64, around: [f32; 3]) -> View {
        let (w, h) = (f64::from(window.0), f64::from(window.1));
        let (pw, ph) = (f64::from(picture.0.max(1)), f64::from(picture.1.max(1)));
        let k = ((w - 2.0 * margin).max(1.0) / pw).min((h - 2.0 * margin).max(1.0) / ph);
        let (width, height) = ((pw * k).round(), (ph * k).round());
        View { x: ((w - width) / 2.0).floor(), y: ((h - height) / 2.0).floor(), width, height, around }
    }
}

pub struct Screen {
    surface: wgpu::Surface<'static>,
    config: wgpu::SurfaceConfiguration,
}

impl Compositor {
    /// Moteur et premier écran d'un coup : la carte choisie doit savoir afficher dans cette fenêtre.
    ///
    /// # Safety
    /// La fenêtre doit rester en vie plus longtemps que l'écran rendu.
    pub unsafe fn for_window(target: WindowTarget, size: (u32, u32)) -> Result<(Compositor, Screen), GpuError> {
        let instance = wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle());
        // SAFETY: garanti par l'appelant.
        let surface = unsafe { open(&instance, target) }?;
        let c = Compositor::new(Gpu::build(instance, Some(&surface))?);
        let screen = c.configure(surface, size)?;
        Ok((c, screen))
    }

    /// Un écran de plus, sur la même carte.
    ///
    /// # Safety
    /// La fenêtre doit rester en vie plus longtemps que l'écran rendu.
    pub unsafe fn screen(&self, target: WindowTarget, size: (u32, u32)) -> Result<Screen, GpuError> {
        // SAFETY: garanti par l'appelant.
        let surface = unsafe { open(&self.gpu.instance, target) }?;
        self.configure(surface, size)
    }

    fn configure(&self, surface: wgpu::Surface<'static>, size: (u32, u32)) -> Result<Screen, GpuError> {
        let caps = surface.get_capabilities(&self.gpu.adapter);
        let format = caps
            .formats
            .iter()
            .copied()
            .find(|f| !f.is_srgb())
            .or_else(|| caps.formats.first().copied())
            .ok_or_else(|| GpuError::Surface("aucun format d'affichage disponible".into()))?;
        let mut config = surface
            .get_default_config(&self.gpu.adapter, size.0.max(1), size.1.max(1))
            .ok_or_else(|| GpuError::Surface("fenêtre incompatible avec la carte graphique".into()))?;
        config.format = format;
        config.present_mode = wgpu::PresentMode::Fifo;
        config.desired_maximum_frame_latency = 1;
        surface.configure(&self.gpu.device, &config);
        Ok(Screen { surface, config })
    }

    pub fn resize(&self, s: &mut Screen, width: u32, height: u32) {
        let max = self.gpu.max_side();
        let (w, h) = (width.clamp(1, max), height.clamp(1, max));
        if (s.config.width, s.config.height) != (w, h) {
            (s.config.width, s.config.height) = (w, h);
            s.surface.configure(&self.gpu.device, &s.config);
        }
    }

    /// Montre une image. Une fenêtre cachée ou en train de changer saute son tour.
    pub fn show(&mut self, s: &Screen, tex: Option<&Tex>, v: &View, strokes: &[Stroke]) -> Result<(), GpuError> {
        let frame = match s.surface.get_current_texture() {
            wgpu::CurrentSurfaceTexture::Success(t) | wgpu::CurrentSurfaceTexture::Suboptimal(t) => t,
            wgpu::CurrentSurfaceTexture::Outdated | wgpu::CurrentSurfaceTexture::Lost => {
                s.surface.configure(&self.gpu.device, &s.config);
                return Ok(());
            }
            wgpu::CurrentSurfaceTexture::Timeout | wgpu::CurrentSurfaceTexture::Occluded => return Ok(()),
            wgpu::CurrentSurfaceTexture::Validation => {
                return Err(GpuError::Surface(self.gpu.take_error().unwrap_or_else(|| "surface invalide".into())));
            }
        };
        let view = frame.texture.create_view(&Default::default());
        self.paint(&view, s.config.format, (s.config.width, s.config.height), tex, v, strokes);
        self.gpu.end();
        self.gpu.queue.present(frame);
        self.gpu.take_error().map_or(Ok(()), |e| Err(GpuError::Device(e)))
    }

    /// La même chose hors écran, pour les essais et les captures : RGBA, 8 bits.
    pub fn show_offscreen(
        &mut self,
        size: (u32, u32),
        tex: Option<&Tex>,
        v: &View,
        strokes: &[Stroke],
    ) -> Result<Vec<u8>, GpuError> {
        let to = self.gpu.texture(size.0, size.1, wgpu::TextureFormat::Rgba8Unorm);
        self.paint(&to.view, wgpu::TextureFormat::Rgba8Unorm, size, tex, v, strokes);
        let out = self.rgba(&to);
        self.gpu.end();
        out
    }

    fn paint(
        &mut self,
        to: &wgpu::TextureView,
        format: wgpu::TextureFormat,
        size: (u32, u32),
        tex: Option<&Tex>,
        v: &View,
        strokes: &[Stroke],
    ) {
        let (w, h) = (v.width.max(1.0), v.height.max(1.0));
        let [r, g, b] = v.around;
        // Sans image, tout est autour.
        let shown = if tex.is_some() { (w, h) } else { (-10.0, -10.0) };
        let ratio = tex.map_or(1.0, |t| f64::from(t.width) / w);
        let filter = if ratio > 1.02 {
            2.0
        } else if ratio < 0.34 {
            1.0
        } else {
            0.0
        };
        let p = [
            [1.0 / w as f32, 0.0, (-v.x / w) as f32, 0.0],
            [0.0, 1.0 / h as f32, (-v.y / h) as f32, 0.0],
            [r, g, b, 1.0],
            [shown.0 as f32, shown.1 as f32, 0.0, filter],
        ];
        self.gpu.pass(&Pass {
            shader: "fs_screen",
            to,
            format,
            clear: true,
            mix: Mix::Replace,
            inputs: [tex.map(|t| &t.view), None, None],
            cube: None,
            params: p.as_flattened(),
        });
        let list: Vec<[f32; 12]> = strokes
            .iter()
            .map(|s| {
                let [r, g, b, a] = s.color;
                let ab = [s.a.0, s.a.1, s.b.0, s.b.1].map(|v| v as f32);
                [ab[0], ab[1], ab[2], ab[3], r, g, b, a, s.width as f32 / 2.0, size.0 as f32, size.1 as f32, 0.0]
            })
            .collect();
        self.gpu.strokes(to, format, &list);
    }
}

unsafe fn open(instance: &wgpu::Instance, target: WindowTarget) -> Result<wgpu::Surface<'static>, GpuError> {
    unsafe {
        instance.create_surface_unsafe(wgpu::SurfaceTargetUnsafe::RawHandle {
            raw_display_handle: Some(target.display),
            raw_window_handle: target.window,
        })
    }
    .map_err(|e| GpuError::Surface(e.to_string()))
}
