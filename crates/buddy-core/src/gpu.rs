//! Dispositivo de GPU compartilhado pelas janelas (wgpu sobre DirectX 12).
//!
//! Uma pipeline desenha um sprite por vez. Cada sprite sheet vira uma textura
//! com o seu próprio bind group; o resto (posição, quadro, monitor) vai junto
//! com o comando de desenho ("immediates"). São poucos sprites, e assim não há
//! nenhum buffer para atualizar a cada quadro, o que custava mais que desenhar.

use std::borrow::Cow;
use std::collections::HashMap;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use winit::event_loop::OwnedDisplayHandle;

use crate::overlay::Draw;
use crate::scene::{Scene, Sheet};

/// Um sheet que não aparece há este tempo sai da memória.
const KEEP: Duration = Duration::from_secs(30);

const DRAW_SIZE: u32 = size_of::<Draw>() as u32;

pub struct Gpu {
    pub adapter: wgpu::Adapter,
    pub device: wgpu::Device,
    pub queue: wgpu::Queue,
    pub format: wgpu::TextureFormat,
    pub alpha_mode: wgpu::CompositeAlphaMode,
    pub present_mode: wgpu::PresentMode,
    pub pipeline: wgpu::RenderPipeline,
    /// Só os que apareceram há pouco, e quando cada um apareceu.
    sheets: HashMap<Sheet, (wgpu::BindGroup, Instant)>,
    sheet_layout: wgpu::BindGroupLayout,
    sampler: wgpu::Sampler,
    /// O wgpu avisou que não dá mais para usar.
    lost: Arc<AtomicBool>,
}

/// Instância do wgpu só com DX12 e apresentação via DirectComposition,
/// que é o que permite janela com transparência por pixel.
pub fn create_instance(display: OwnedDisplayHandle) -> wgpu::Instance {
    let mut desc = wgpu::InstanceDescriptor::new_with_display_handle(Box::new(display));
    desc.backends = wgpu::Backends::DX12;
    desc.backend_options.dx12.presentation_system = wgpu::Dx12SwapchainKind::DxgiFromVisual;
    wgpu::Instance::new(desc)
}

impl Gpu {
    /// `surface` é a primeira janela criada: serve para escolher uma GPU
    /// capaz de apresentar nela e para descobrir os formatos aceitos.
    pub fn new(instance: &wgpu::Instance, surface: &wgpu::Surface) -> Result<Self, Box<dyn std::error::Error>> {
        pollster::block_on(Self::new_async(instance, surface))
    }

    async fn new_async(
        instance: &wgpu::Instance,
        surface: &wgpu::Surface<'_>,
    ) -> Result<Self, Box<dyn std::error::Error>> {
        let adapter = instance
            .request_adapter(&wgpu::RequestAdapterOptions { compatible_surface: Some(surface), ..Default::default() })
            .await?;
        let (device, queue) = adapter
            .request_device(&wgpu::DeviceDescriptor {
                label: Some("buddy-core"),
                required_features: wgpu::Features::IMMEDIATES,
                required_limits: wgpu::Limits { max_immediate_size: DRAW_SIZE, ..Default::default() },
                // São poucas texturas pequenas: os blocos do modo normal só
                // ocupariam memória (uns 60 MB a mais).
                memory_hints: wgpu::MemoryHints::MemoryUsage,
                ..Default::default()
            })
            .await?;

        // Driver atualizado ou reiniciado, Área de Trabalho Remota... Sem
        // tratar, o wgpu derrubaria o app; assim o `App` recria tudo.
        let lost = Arc::new(AtomicBool::new(false));
        let flag = lost.clone();
        device.set_device_lost_callback(move |reason, message| {
            eprintln!("GPU perdida ({reason:?}): {message}");
            flag.store(true, Ordering::Relaxed);
        });
        let flag = lost.clone();
        device.on_uncaptured_error(Arc::new(move |e| {
            eprintln!("erro da GPU: {e}");
            flag.store(true, Ordering::Relaxed);
        }));

        let caps = surface.get_capabilities(&adapter);
        // Formato sem conversão sRGB: as cores do PNG são mostradas como estão.
        let format = caps
            .formats
            .iter()
            .copied()
            .find(|f| !f.is_srgb())
            .or(caps.formats.first().copied())
            .ok_or(t!("a janela não aceita nenhum formato", "the window does not accept any format"))?;
        let alpha_mode = [wgpu::CompositeAlphaMode::PreMultiplied, wgpu::CompositeAlphaMode::PostMultiplied]
            .into_iter()
            .find(|m| caps.alpha_modes.contains(m))
            .ok_or(t!(
                "esta GPU/driver não suporta janela transparente",
                "this GPU/driver does not support transparent windows"
            ))?;
        // Mailbox apresenta sem bloquear: o ritmo é controlado pelo `App`.
        let present_mode = if caps.present_modes.contains(&wgpu::PresentMode::Mailbox) {
            wgpu::PresentMode::Mailbox
        } else {
            wgpu::PresentMode::Fifo
        };

        let sheet_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("sheet"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                    count: None,
                },
            ],
        });

        // Pixel art: sem suavização ao ampliar.
        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            mag_filter: wgpu::FilterMode::Nearest,
            min_filter: wgpu::FilterMode::Nearest,
            ..Default::default()
        });

        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("sprite pipeline layout"),
            bind_group_layouts: &[Some(&sheet_layout)],
            immediate_size: DRAW_SIZE,
        });
        let shader = device.create_shader_module(wgpu::include_wgsl!("shader.wgsl"));

        let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("sprite pipeline"),
            layout: Some(&pipeline_layout),
            vertex: wgpu::VertexState {
                module: &shader,
                entry_point: Some("vs_main"),
                compilation_options: Default::default(),
                buffers: &[],
            },
            fragment: Some(wgpu::FragmentState {
                module: &shader,
                entry_point: Some("fs_main"),
                compilation_options: Default::default(),
                targets: &[Some(wgpu::ColorTargetState {
                    format,
                    blend: Some(wgpu::BlendState::PREMULTIPLIED_ALPHA_BLENDING),
                    write_mask: wgpu::ColorWrites::ALL,
                })],
            }),
            primitive: wgpu::PrimitiveState { topology: wgpu::PrimitiveTopology::TriangleStrip, ..Default::default() },
            depth_stencil: None,
            multisample: wgpu::MultisampleState::default(),
            multiview_mask: None,
            cache: None,
        });

        Ok(Self {
            adapter,
            device,
            queue,
            format,
            alpha_mode,
            present_mode,
            pipeline,
            sheets: HashMap::new(),
            sheet_layout,
            sampler,
            lost,
        })
    }

    pub fn is_lost(&self) -> bool {
        self.lost.load(Ordering::Relaxed)
    }

    /// Pergunta ao DirectX se a GPU ainda vale. Sem desenhar nada (pausado,
    /// todos dormindo) o wgpu não perceberia.
    pub fn check(&self) {
        // SAFETY: só uma consulta, com o dispositivo vivo durante a chamada.
        let removed = unsafe {
            self.device
                .as_hal::<wgpu::hal::api::Dx12>()
                .is_some_and(|d| d.raw_device().GetDeviceRemovedReason().is_err())
        };
        if removed {
            self.lost.store(true, Ordering::Relaxed);
        }
    }

    pub fn sheet(&self, sheet: Sheet) -> Option<&wgpu::BindGroup> {
        self.sheets.get(&sheet).map(|(group, _)| group)
    }

    /// Esquece todos (os buddies mudaram).
    pub fn forget_sheets(&mut self) {
        self.sheets.clear();
    }

    /// Traz os sheets que a cena usa, feitos por `make`, e solta os que
    /// não aparecem há um tempo.
    pub fn prepare<'a>(&mut self, scene: &Scene, now: Instant, make: impl Fn(Sheet) -> Cow<'a, image::RgbaImage>) {
        for &(sheet, _) in scene.sprites() {
            if let Some((_, seen)) = self.sheets.get_mut(&sheet) {
                *seen = now;
            } else {
                let group = self.sheet_group(&make(sheet));
                self.sheets.insert(sheet, (group, now));
            }
        }
        self.sheets.retain(|_, (_, seen)| now.duration_since(*seen) < KEEP);
    }

    fn sheet_group(&self, img: &image::RgbaImage) -> wgpu::BindGroup {
        let view = upload_sheet(&self.device, &self.queue, img);
        self.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("sheet"),
            layout: &self.sheet_layout,
            entries: &[
                wgpu::BindGroupEntry { binding: 0, resource: wgpu::BindingResource::TextureView(&view) },
                wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::Sampler(&self.sampler) },
            ],
        })
    }
}

fn upload_sheet(device: &wgpu::Device, queue: &wgpu::Queue, img: &image::RgbaImage) -> wgpu::TextureView {
    let size = wgpu::Extent3d { width: img.width(), height: img.height(), depth_or_array_layers: 1 };
    let texture = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("sprite sheet"),
        size,
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: wgpu::TextureFormat::Rgba8Unorm,
        usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
        view_formats: &[],
    });
    queue.write_texture(
        texture.as_image_copy(),
        img.as_raw(),
        wgpu::TexelCopyBufferLayout {
            offset: 0,
            bytes_per_row: Some(4 * img.width()),
            rows_per_image: Some(img.height()),
        },
        size,
    );
    texture.create_view(&Default::default())
}
