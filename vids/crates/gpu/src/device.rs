//! La carte graphique : passes, textures réemployées, et rien d'autre.

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use crate::GpuError;

pub const WORK: wgpu::TextureFormat = wgpu::TextureFormat::Rgba16Float;
const SHADER: &str = concat!(include_str!("shaders/common.wgsl"), "\n", include_str!("shaders/effects.wgsl"));
/// Réglages d'une passe : 64 vecteurs.
const SLOT: usize = 1024;
const SLOTS: usize = 256;
/// Une texture inutilisée pendant tant d'images est rendue.
const IDLE: u64 = 40;

pub struct Tex {
    pub texture: wgpu::Texture,
    pub view: wgpu::TextureView,
    pub width: u32,
    pub height: u32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Mix {
    /// Remplace.
    Replace,
    /// Se pose par-dessus.
    Over,
    Max,
    Multiply,
}

pub struct Pass<'a> {
    pub shader: &'static str,
    pub to: &'a wgpu::TextureView,
    pub format: wgpu::TextureFormat,
    pub clear: bool,
    pub mix: Mix,
    pub inputs: [Option<&'a wgpu::TextureView>; 3],
    pub cube: Option<&'a wgpu::TextureView>,
    pub params: &'a [f32],
}

/// Une seule connexion au pilote pour tout le programme : en ouvrir une pendant qu'un autre moteur dessine (l'aperçu
/// pendant un export) fait tomber le chargeur de Vulkan.
pub(crate) fn instance() -> wgpu::Instance {
    let mut only = ONLY.lock().unwrap_or_else(|e| e.into_inner());
    only.get_or_insert_with(|| wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle())).clone()
}

static ONLY: Mutex<Option<wgpu::Instance>> = Mutex::new(None);

/// Après un redémarrage de la carte, Windows peut en changer la liste : la connexion d'avant ne la verrait pas.
/// Ailleurs, on garde la même, pour la raison ci-dessus.
fn renew() {
    if cfg!(windows) {
        *ONLY.lock().unwrap_or_else(|e| e.into_inner()) = None;
    }
}

type Key = (&'static str, wgpu::TextureFormat, Mix);

pub struct Gpu {
    pub instance: wgpu::Instance,
    pub adapter: wgpu::Adapter,
    pub device: wgpu::Device,
    pub queue: wgpu::Queue,
    error: Arc<Mutex<Option<String>>>,
    lost: Arc<AtomicBool>,
    shader: wgpu::ShaderModule,
    layout: wgpu::BindGroupLayout,
    pipeline_layout: wgpu::PipelineLayout,
    pipelines: HashMap<Key, wgpu::RenderPipeline>,
    sampler: wgpu::Sampler,
    params: wgpu::Buffer,
    staged: Vec<u8>,
    encoder: Option<wgpu::CommandEncoder>,
    blank: wgpu::TextureView,
    white: Arc<Tex>,
    blank_cube: wgpu::TextureView,
    pool: Vec<(Arc<Tex>, wgpu::TextureFormat, u64)>,
    tick: u64,
}

/// Fenêtre native où dessiner.
#[derive(Debug, Clone, Copy)]
pub struct WindowTarget {
    pub display: raw_window_handle::RawDisplayHandle,
    pub window: raw_window_handle::RawWindowHandle,
}

impl Gpu {
    pub fn headless() -> Result<Gpu, GpuError> {
        Self::build(instance(), None)
    }

    pub(crate) fn build(instance: wgpu::Instance, surface: Option<&wgpu::Surface<'_>>) -> Result<Gpu, GpuError> {
        let attempt = |fallback: bool| {
            pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
                power_preference: wgpu::PowerPreference::HighPerformance,
                compatible_surface: surface,
                force_fallback_adapter: fallback,
                ..Default::default()
            }))
        };
        // Sans carte graphique, Windows sait la remplacer par le processeur : lent, mais tout marche.
        let adapter = attempt(false).or_else(|_| attempt(true)).map_err(|e| GpuError::NoAdapter(e.to_string()))?;
        let limits =
            wgpu::Limits { max_texture_dimension_2d: adapter.limits().max_texture_dimension_2d, ..Default::default() };
        let (device, queue) = pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor {
            label: Some("openvids"),
            required_limits: limits,
            ..Default::default()
        }))
        .map_err(|e| GpuError::Device(e.to_string()))?;
        let error = Arc::new(Mutex::new(None::<String>));
        let sink = error.clone();
        device.on_uncaptured_error(Arc::new(move |e: wgpu::Error| {
            if let Ok(mut slot) = sink.lock() {
                slot.get_or_insert_with(|| e.to_string());
            }
        }));
        let lost = Arc::new(AtomicBool::new(false));
        let flag = lost.clone();
        device.set_device_lost_callback(move |_, _| {
            // Une carte qu'on referme soi-même passe aussi par ici : personne ne regarde plus le drapeau.
            flag.store(true, Ordering::Release);
        });
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("openvids"),
            source: wgpu::ShaderSource::Wgsl(SHADER.into()),
        });
        let texture = |binding, view_dimension| wgpu::BindGroupLayoutEntry {
            binding,
            visibility: wgpu::ShaderStages::FRAGMENT,
            ty: wgpu::BindingType::Texture {
                sample_type: wgpu::TextureSampleType::Float { filterable: true },
                view_dimension,
                multisampled: false,
            },
            count: None,
        };
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("passe"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: true,
                        min_binding_size: None,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                    count: None,
                },
                texture(2, wgpu::TextureViewDimension::D2),
                texture(3, wgpu::TextureViewDimension::D2),
                texture(4, wgpu::TextureViewDimension::D2),
                texture(5, wgpu::TextureViewDimension::D3),
            ],
        });
        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("passe"),
            bind_group_layouts: &[Some(&layout)],
            immediate_size: 0,
        });
        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            ..Default::default()
        });
        let params = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("réglages"),
            size: (SLOT * SLOTS) as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let small = |depth: u32, dimension, byte: u8| {
            let t = device.create_texture(&wgpu::TextureDescriptor {
                label: None,
                size: wgpu::Extent3d { width: 1, height: 1, depth_or_array_layers: depth },
                mip_level_count: 1,
                sample_count: 1,
                dimension,
                format: wgpu::TextureFormat::Rgba8Unorm,
                usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
                view_formats: &[],
            });
            queue.write_texture(
                t.as_image_copy(),
                &[byte; 4],
                wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(4), rows_per_image: Some(1) },
                wgpu::Extent3d { width: 1, height: 1, depth_or_array_layers: 1 },
            );
            t
        };
        let white = small(1, wgpu::TextureDimension::D2, 255);
        let view = |t: &wgpu::Texture| t.create_view(&Default::default());
        let blank = view(&small(1, wgpu::TextureDimension::D2, 0));
        let blank_cube = view(&small(1, wgpu::TextureDimension::D3, 0));
        let white = Arc::new(Tex { view: view(&white), texture: white, width: 1, height: 1 });
        Ok(Gpu {
            blank,
            blank_cube,
            white,
            instance,
            adapter,
            device,
            queue,
            error,
            lost,
            shader,
            layout,
            pipeline_layout,
            pipelines: HashMap::new(),
            sampler,
            params,
            staged: Vec::new(),
            encoder: None,
            pool: Vec::new(),
            tick: 0,
        })
    }

    pub fn name(&self) -> String {
        self.adapter.get_info().name
    }

    /// Le premier incident depuis le dernier appel.
    pub fn take_error(&self) -> Option<String> {
        self.error.lock().ok().and_then(|mut s| s.take())
    }

    /// La carte a-t-elle redémarré ? Si oui, plus rien de ce moteur ne sert : il faut en ouvrir un autre.
    pub fn lost(&self) -> bool {
        let _ = self.device.poll(wgpu::PollType::Poll);
        let lost = self.lost.load(Ordering::Acquire);
        if lost {
            renew();
        }
        lost
    }

    /// Le travail envoyé à la carte s'est-il bien passé ?
    pub fn outcome(&self) -> Result<(), GpuError> {
        let error = self.take_error();
        if self.lost() {
            return Err(GpuError::Lost);
        }
        error.map_or(Ok(()), |e| Err(GpuError::Device(e)))
    }

    pub fn max_side(&self) -> u32 {
        self.device.limits().max_texture_dimension_2d
    }

    pub fn white(&self) -> Arc<Tex> {
        self.white.clone()
    }

    /// Une texture libre de cette taille, ou une neuve. Elle redevient libre quand plus personne ne la tient.
    pub fn texture(&mut self, width: u32, height: u32, format: wgpu::TextureFormat) -> Arc<Tex> {
        let max = self.max_side();
        let (width, height) = (width.clamp(1, max), height.clamp(1, max));
        let tick = self.tick;
        if let Some((t, _, used)) = self
            .pool
            .iter_mut()
            .find(|(t, f, _)| *f == format && (t.width, t.height) == (width, height) && Arc::strong_count(t) == 1)
        {
            *used = tick;
            return t.clone();
        }
        let usage = wgpu::TextureUsages::TEXTURE_BINDING
            | wgpu::TextureUsages::RENDER_ATTACHMENT
            | wgpu::TextureUsages::COPY_SRC
            | wgpu::TextureUsages::COPY_DST;
        let t = Arc::new(self.new_texture((width, height, 1), format, usage, wgpu::TextureDimension::D2));
        self.pool.push((t.clone(), format, tick));
        t
    }

    pub fn work(&mut self, width: u32, height: u32) -> Arc<Tex> {
        self.texture(width, height, WORK)
    }

    pub fn new_texture(
        &self,
        (width, height, depth): (u32, u32, u32),
        format: wgpu::TextureFormat,
        usage: wgpu::TextureUsages,
        dimension: wgpu::TextureDimension,
    ) -> Tex {
        let texture = self.device.create_texture(&wgpu::TextureDescriptor {
            label: None,
            size: wgpu::Extent3d { width, height, depth_or_array_layers: depth },
            mip_level_count: 1,
            sample_count: 1,
            dimension,
            format,
            usage,
            view_formats: &[],
        });
        Tex { view: texture.create_view(&Default::default()), texture, width, height }
    }

    /// Texture remplie depuis la mémoire. `stride` : octets d'une ligne.
    pub fn upload(
        &mut self,
        width: u32,
        height: u32,
        format: wgpu::TextureFormat,
        data: &[u8],
        stride: u32,
    ) -> Arc<Tex> {
        let t = self.texture(width, height, format);
        let texel = format.block_copy_size(None).unwrap_or(4);
        let size = wgpu::Extent3d { width: t.width.min(width), height: t.height.min(height), depth_or_array_layers: 1 };
        // Une image plus petite qu'annoncé laisse du noir : mieux qu'une erreur de la carte.
        let need = stride as usize * (size.height as usize - 1) + (size.width * texel) as usize;
        if data.len() >= need {
            // Ce qui est déjà en file utilise peut-être cette texture : l'écriture passerait avant.
            self.flush();
            self.queue.write_texture(
                t.texture.as_image_copy(),
                data,
                wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(stride),
                    rows_per_image: Some(size.height),
                },
                size,
            );
        }
        t
    }

    pub fn upload_cube(&self, size: u32, rgba: &[half::f16]) -> Tex {
        let t = self.new_texture(
            (size, size, size),
            WORK,
            wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            wgpu::TextureDimension::D3,
        );
        self.queue.write_texture(
            t.texture.as_image_copy(),
            bytemuck::cast_slice(rgba),
            wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(size * 8), rows_per_image: Some(size) },
            wgpu::Extent3d { width: size, height: size, depth_or_array_layers: size },
        );
        t
    }

    fn pipeline(&mut self, key: Key) -> &wgpu::RenderPipeline {
        let (device, shader, layout) = (&self.device, &self.shader, &self.pipeline_layout);
        self.pipelines.entry(key).or_insert_with(|| {
            let (entry, format, mix) = key;
            let same = |src_factor, dst_factor, operation| {
                let c = wgpu::BlendComponent { src_factor, dst_factor, operation };
                Some(wgpu::BlendState { color: c, alpha: c })
            };
            use wgpu::{BlendFactor as F, BlendOperation as O};
            let blend = match mix {
                Mix::Replace => None,
                Mix::Over => same(F::One, F::OneMinusSrcAlpha, O::Add),
                Mix::Max => same(F::One, F::One, O::Max),
                Mix::Multiply => same(F::Zero, F::Src, O::Add),
            };
            let strokes = entry == "fs_stroke";
            let attributes = wgpu::vertex_attr_array![0 => Float32x4, 1 => Float32x4, 2 => Float32x4];
            let buffer = wgpu::VertexBufferLayout {
                array_stride: 48,
                step_mode: wgpu::VertexStepMode::Instance,
                attributes: &attributes,
            };
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some(entry),
                layout: Some(layout),
                vertex: wgpu::VertexState {
                    module: shader,
                    entry_point: Some(if strokes { "vs_stroke" } else { "vs" }),
                    compilation_options: Default::default(),
                    buffers: if strokes { std::slice::from_ref(&buffer).to_vec() } else { vec![] }
                        .into_iter()
                        .map(Some)
                        .collect::<Vec<_>>()
                        .as_slice(),
                },
                fragment: Some(wgpu::FragmentState {
                    module: shader,
                    entry_point: Some(entry),
                    compilation_options: Default::default(),
                    targets: &[Some(wgpu::ColorTargetState { format, blend, write_mask: wgpu::ColorWrites::ALL })],
                }),
                primitive: wgpu::PrimitiveState {
                    topology: if strokes {
                        wgpu::PrimitiveTopology::TriangleStrip
                    } else {
                        wgpu::PrimitiveTopology::TriangleList
                    },
                    ..Default::default()
                },
                depth_stencil: None,
                multisample: Default::default(),
                multiview_mask: None,
                cache: None,
            })
        })
    }

    pub fn pass(&mut self, p: &Pass<'_>) {
        self.record(p, None);
    }

    /// Traits de l'interface, par-dessus l'image. Douze nombres par trait.
    pub fn strokes(&mut self, to: &wgpu::TextureView, format: wgpu::TextureFormat, strokes: &[[f32; 12]]) {
        if strokes.is_empty() {
            return;
        }
        let data: &[u8] = bytemuck::cast_slice(strokes);
        let buffer = self.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("traits"),
            size: data.len() as u64,
            usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        self.queue.write_buffer(&buffer, 0, data);
        let p = Pass {
            shader: "fs_stroke",
            to,
            format,
            clear: false,
            mix: Mix::Over,
            inputs: [None; 3],
            cube: None,
            params: &[],
        };
        self.record(&p, Some((&buffer, strokes.len() as u32)));
    }

    fn record(&mut self, p: &Pass<'_>, strokes: Option<(&wgpu::Buffer, u32)>) {
        if self.staged.len() + SLOT > SLOT * SLOTS {
            self.flush();
        }
        let offset = self.staged.len();
        let bytes: &[u8] = bytemuck::cast_slice(p.params);
        self.staged.extend_from_slice(bytes.get(..bytes.len().min(SLOT)).unwrap_or(&[]));
        self.staged.resize(offset + SLOT, 0);
        let view = |i: usize| p.inputs.get(i).copied().flatten().unwrap_or(&self.blank);
        let entry = |binding, v| wgpu::BindGroupEntry { binding, resource: wgpu::BindingResource::TextureView(v) };
        let group = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: None,
            layout: &self.layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::Buffer(wgpu::BufferBinding {
                        buffer: &self.params,
                        offset: 0,
                        size: std::num::NonZeroU64::new(SLOT as u64),
                    }),
                },
                wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::Sampler(&self.sampler) },
                entry(2, view(0)),
                entry(3, view(1)),
                entry(4, view(2)),
                entry(5, p.cube.unwrap_or(&self.blank_cube)),
            ],
        });
        let mut encoder =
            self.encoder.take().unwrap_or_else(|| self.device.create_command_encoder(&Default::default()));
        {
            let pipeline = self.pipeline((p.shader, p.format, p.mix));
            let mut r = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some(p.shader),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: p.to,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: if p.clear { wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT) } else { wgpu::LoadOp::Load },
                        store: wgpu::StoreOp::Store,
                    },
                })],
                ..Default::default()
            });
            r.set_pipeline(pipeline);
            r.set_bind_group(0, &group, &[offset as u32]);
            match strokes {
                Some((b, n)) => {
                    r.set_vertex_buffer(0, b.slice(..));
                    r.draw(0..4, 0..n);
                }
                None => r.draw(0..3, 0..1),
            }
        }
        self.encoder = Some(encoder);
    }

    pub fn encoder(&mut self) -> &mut wgpu::CommandEncoder {
        self.encoder.get_or_insert_with(|| self.device.create_command_encoder(&Default::default()))
    }

    /// Envoie à la carte ce qui a été enregistré.
    pub fn flush(&mut self) {
        if let Some(e) = self.encoder.take() {
            self.queue.write_buffer(&self.params, 0, &self.staged);
            self.queue.submit([e.finish()]);
        }
        self.staged.clear();
    }

    /// Fin d'une image : ce qui ne sert plus est rendu.
    pub fn end(&mut self) {
        self.flush();
        self.tick += 1;
        let tick = self.tick;
        for (t, _, used) in &mut self.pool {
            if Arc::strong_count(t) > 1 {
                *used = tick;
            }
        }
        self.pool.retain(|(_, _, used)| *used + IDLE > tick);
    }

    /// Mémoire tenue par les textures.
    pub fn held(&self) -> usize {
        let one = |t: &Tex, f: wgpu::TextureFormat| {
            t.width as usize * t.height as usize * f.block_copy_size(None).unwrap_or(4) as usize
        };
        self.pool.iter().map(|(t, f, _)| one(t, *f)).sum()
    }
}
