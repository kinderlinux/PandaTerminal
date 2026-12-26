use std::collections::HashMap;
use std::sync::Arc;

use wgpu::util::DeviceExt;
use winit::dpi::PhysicalSize;
use winit::window::Window;

use crate::font::Font;
use crate::grid::{Cell, Color, Grid};
use crate::settings::SettingsView;

const ATLAS_SIZE: u32 = 1024;

#[repr(C)]
#[derive(Clone, Copy)]
struct Vertex {
    position: [f32; 2],
    uv: [f32; 2],
    color: [f32; 4],
    textured: f32,
}

#[derive(Clone, Copy)]
struct Glyph {
    x: u32,
    y: u32,
    width: u32,
    height: u32,
    xmin: i32,
    ymin: i32,
}

pub struct Renderer {
    pub surface: wgpu::Surface<'static>,
    adapter: wgpu::Adapter,
    device: wgpu::Device,
    queue: wgpu::Queue,
    config: wgpu::SurfaceConfiguration,
    pipeline: wgpu::RenderPipeline,
    atlas: wgpu::Texture,
    bind_group: wgpu::BindGroup,
    vertices: Vec<Vertex>,
    font: Font,
    logical_font_size: f32,
    font_family: Option<String>,
    scale_factor: f64,
    logical_padding: f32,
    pub padding: f32,
    glyphs: HashMap<char, Glyph>,
    pen_x: u32,
    pen_y: u32,
    row_height: u32,
    pub cell_width: u32,
    pub cell_height: u32,
    pub size: PhysicalSize<u32>,
}

impl Renderer {
    pub async fn new(
        window: Arc<Window>,
        settings: &crate::config::Config,
    ) -> Result<Self, String> {
        let size = window.inner_size();
        let scale_factor = window.scale_factor();
        let backends = wgpu::Backends::VULKAN | wgpu::Backends::METAL | wgpu::Backends::GL;
        let instance = wgpu::Instance::new(wgpu::InstanceDescriptor {
            backends,
            dx12_shader_compiler: Default::default(),
            flags: wgpu::InstanceFlags::default(),
            gles_minor_version: wgpu::Gles3MinorVersion::Automatic,
        });
        let surface = instance
            .create_surface(window)
            .map_err(|error| error.to_string())?;
        let adapter = instance
            .request_adapter(&wgpu::RequestAdapterOptions {
                power_preference: wgpu::PowerPreference::HighPerformance,
                compatible_surface: Some(&surface),
                force_fallback_adapter: false,
            })
            .await
            .ok_or_else(|| "No compatible GPU adapter was found".to_owned())?;
        let (device, queue) = adapter
            .request_device(
                &wgpu::DeviceDescriptor {
                    label: Some("PandaTerminal device"),
                    required_features: wgpu::Features::empty(),
                    required_limits: wgpu::Limits::default(),
                },
                None,
            )
            .await
            .map_err(|error| format!("failed to create GPU device: {error}"))?;
        let capabilities = surface.get_capabilities(&adapter);
        if capabilities.present_modes.is_empty() {
            eprintln!(
                "warning: GPU surface reported no present modes; skipping surface configuration"
            );
            return Err("GPU surface has no supported present modes".to_owned());
        }
        let format = capabilities
            .formats
            .iter()
            .copied()
            .find(|format| format.is_srgb())
            .or_else(|| capabilities.formats.first().copied())
            .ok_or_else(|| "GPU surface has no supported texture formats".to_owned())?;
        let alpha_mode = capabilities
            .alpha_modes
            .first()
            .copied()
            .ok_or_else(|| "GPU surface has no supported alpha modes".to_owned())?;
        let present_mode = select_present_mode(&capabilities.present_modes)
            .ok_or_else(|| "GPU surface has no supported present modes".to_owned())?;
        let config = wgpu::SurfaceConfiguration {
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
            format,
            width: size.width.max(1),
            height: size.height.max(1),
            present_mode,
            desired_maximum_frame_latency: 2,
            alpha_mode,
            view_formats: vec![],
        };
        surface.configure(&device, &config);

        let font = Font::load(
            settings.font_size,
            scale_factor,
            settings.font_family.as_deref(),
        )?;
        let atlas = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("PandaTerminal glyph atlas"),
            size: wgpu::Extent3d {
                width: ATLAS_SIZE,
                height: ATLAS_SIZE,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::R8Unorm,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        });
        queue.write_texture(
            wgpu::ImageCopyTexture {
                texture: &atlas,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            &[255],
            wgpu::ImageDataLayout {
                offset: 0,
                bytes_per_row: Some(1),
                rows_per_image: Some(1),
            },
            wgpu::Extent3d {
                width: 1,
                height: 1,
                depth_or_array_layers: 1,
            },
        );
        let atlas_view = atlas.create_view(&Default::default());
        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            mag_filter: wgpu::FilterMode::Nearest,
            min_filter: wgpu::FilterMode::Nearest,
            ..Default::default()
        });
        let bind_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("glyph atlas bindings"),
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
        let bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("glyph atlas bind group"),
            layout: &bind_layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(&atlas_view),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::Sampler(&sampler),
                },
            ],
        });
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("terminal quad shader"),
            source: wgpu::ShaderSource::Wgsl(SHADER.into()),
        });
        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("terminal pipeline layout"),
            bind_group_layouts: &[&bind_layout],
            push_constant_ranges: &[],
        });
        let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("terminal pipeline"),
            layout: Some(&pipeline_layout),
            vertex: wgpu::VertexState {
                module: &shader,
                entry_point: "vs_main",
                buffers: &[wgpu::VertexBufferLayout {
                    array_stride: std::mem::size_of::<Vertex>() as u64,
                    step_mode: wgpu::VertexStepMode::Vertex,
                    attributes: &wgpu::vertex_attr_array![0 => Float32x2, 1 => Float32x2, 2 => Float32x4, 3 => Float32],
                }],
            },
            fragment: Some(wgpu::FragmentState {
                module: &shader,
                entry_point: "fs_main",
                targets: &[Some(wgpu::ColorTargetState { format, blend: Some(wgpu::BlendState::ALPHA_BLENDING), write_mask: wgpu::ColorWrites::ALL })],
            }),
            primitive: wgpu::PrimitiveState::default(),
            depth_stencil: None,
            multisample: wgpu::MultisampleState::default(),
            multiview: None,
        });
        let cell_width = font.cell_width;
        let cell_height = font.cell_height;
        Ok(Self {
            surface,
            adapter,
            device,
            queue,
            config,
            pipeline,
            atlas,
            bind_group,
            vertices: Vec::new(),
            font,
            logical_font_size: settings.font_size,
            font_family: settings.font_family.clone(),
            scale_factor,
            logical_padding: settings.padding,
            padding: settings.padding * scale_factor as f32,
            glyphs: HashMap::new(),
            pen_x: 1,
            pen_y: 0,
            row_height: 0,
            cell_width,
            cell_height,
            size,
        })
    }

    pub fn resize(&mut self, size: PhysicalSize<u32>) {
        if size.width == 0 || size.height == 0 {
            return;
        }
        if size.width == self.config.width && size.height == self.config.height {
            return;
        }
        let capabilities = self.surface.get_capabilities(&self.adapter);
        let Some(present_mode) = select_present_mode(&capabilities.present_modes) else {
            eprintln!("warning: GPU surface reported no present modes during resize; keeping current configuration");
            return;
        };
        self.config.present_mode = present_mode;
        self.size = size;
        self.config.width = size.width;
        self.config.height = size.height;
        self.surface.configure(&self.device, &self.config);
    }

    pub fn set_scale(&mut self, scale: f64) {
        if self
            .set_font_options(self.logical_font_size, self.font_family.clone(), scale)
            .is_ok()
        {
            self.scale_factor = scale;
            self.padding = self.logical_padding * scale as f32;
        } else {
            eprintln!("warning: failed to reload font for the new DPI scale");
        }
    }

    pub fn set_padding(&mut self, padding: f32) {
        self.logical_padding = padding.clamp(0.0, 64.0);
        self.padding = self.logical_padding * self.scale_factor as f32;
    }

    pub fn set_font_options(
        &mut self,
        logical_size: f32,
        family: Option<String>,
        scale_factor: f64,
    ) -> Result<(), String> {
        let font = Font::load(logical_size, scale_factor, family.as_deref())?;
        self.cell_width = font.cell_width;
        self.cell_height = font.cell_height;
        self.font = font;
        self.logical_font_size = logical_size;
        self.font_family = family;
        self.scale_factor = scale_factor;
        self.padding = self.logical_padding * scale_factor as f32;
        self.glyphs.clear();
        self.reset_glyph_atlas();
        self.pen_x = 1;
        self.pen_y = 0;
        self.row_height = 0;
        Ok(())
    }

    fn reset_glyph_atlas(&mut self) {
        let blank = vec![0_u8; (ATLAS_SIZE * ATLAS_SIZE) as usize];
        self.queue.write_texture(
            wgpu::ImageCopyTexture {
                texture: &self.atlas,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            &blank,
            wgpu::ImageDataLayout {
                offset: 0,
                bytes_per_row: Some(ATLAS_SIZE),
                rows_per_image: Some(ATLAS_SIZE),
            },
            wgpu::Extent3d {
                width: ATLAS_SIZE,
                height: ATLAS_SIZE,
                depth_or_array_layers: 1,
            },
        );
        self.queue.write_texture(
            wgpu::ImageCopyTexture {
                texture: &self.atlas,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            &[255],
            wgpu::ImageDataLayout {
                offset: 0,
                bytes_per_row: Some(1),
                rows_per_image: Some(1),
            },
            wgpu::Extent3d {
                width: 1,
                height: 1,
                depth_or_array_layers: 1,
            },
        );
    }

    pub fn grid_size(&self) -> (usize, usize) {
        let width = self.size.width as f32 - self.padding * 2.0 - 2.0;
        let height = self.size.height as f32 - self.padding * 2.0 - 2.0;
        (
            (width / self.cell_width as f32).floor().max(1.0) as usize,
            (height / self.cell_height as f32).floor().max(1.0) as usize,
        )
    }

    pub fn render(
        &mut self,
        grid: &Grid,
        settings: Option<&SettingsView>,
        notice: Option<&str>,
    ) -> Result<(), wgpu::SurfaceError> {
        self.vertices.clear();
        let width = self.size.width as f32;
        let height = self.size.height as f32;
        self.rect(0.0, 0.0, width, height, [0.08, 0.10, 0.13, 1.0]);
        self.rect(1.0, 1.0, width - 2.0, height - 2.0, [0.09, 0.11, 0.15, 1.0]);
        let origin_x = self.padding + 1.0;
        let origin_y = self.padding + 1.0;
        for (row_index, row) in grid.visible_lines().enumerate() {
            for (col, cell) in row.iter().enumerate() {
                self.draw_cell(origin_x, origin_y, row_index, col, cell);
            }
        }
        if grid.cursor_visible && grid.scroll_offset == 0 {
            let cursor_height = 2.0;
            self.rect(
                origin_x + grid.cursor_x as f32 * self.cell_width as f32,
                origin_y + grid.cursor_y as f32 * self.cell_height as f32 + self.cell_height as f32
                    - cursor_height,
                self.cell_width as f32,
                cursor_height,
                [0.44, 0.78, 0.98, 1.0],
            );
        }
        if let Some(settings) = settings {
            self.draw_settings(settings.lines());
        }
        if let Some(notice) = notice {
            self.draw_notice(notice);
        }
        let output = self.surface.get_current_texture()?;
        let view = output.texture.create_view(&Default::default());
        let mut vertex_bytes =
            Vec::with_capacity(self.vertices.len() * std::mem::size_of::<Vertex>());
        for vertex in &self.vertices {
            for value in vertex
                .position
                .into_iter()
                .chain(vertex.uv)
                .chain(vertex.color)
                .chain([vertex.textured])
            {
                vertex_bytes.extend_from_slice(&value.to_ne_bytes());
            }
        }
        let buffer = self
            .device
            .create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some("terminal vertices"),
                contents: &vertex_bytes,
                usage: wgpu::BufferUsages::VERTEX,
            });
        let mut encoder = self
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("terminal render encoder"),
            });
        {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("terminal render pass"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &view,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color::BLACK),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: None,
                occlusion_query_set: None,
                timestamp_writes: None,
            });
            pass.set_pipeline(&self.pipeline);
            pass.set_bind_group(0, &self.bind_group, &[]);
            pass.set_vertex_buffer(0, buffer.slice(..));
            pass.draw(0..self.vertices.len() as u32, 0..1);
        }
        self.queue.submit(Some(encoder.finish()));
        output.present();
        Ok(())
    }

    fn draw_cell(&mut self, x: f32, y: f32, row: usize, col: usize, cell: &Cell) {
        let mut fg = color(cell.style.fg, true);
        let mut bg = color(cell.style.bg, false);
        if cell.style.inverse {
            std::mem::swap(&mut fg, &mut bg);
        }
        if cell.style.dim {
            fg[0] *= 0.68;
            fg[1] *= 0.68;
            fg[2] *= 0.68;
        }
        let px = x + col as f32 * self.cell_width as f32;
        let py = y + row as f32 * self.cell_height as f32;
        if bg[3] > 0.0 {
            self.rect(px, py, self.cell_width as f32, self.cell_height as f32, bg);
        }
        if cell.ch == '\0' || cell.ch == ' ' {
            return;
        }
        let glyph = self.ensure_glyph(cell.ch);
        if glyph.width == 0 || glyph.height == 0 {
            return;
        }
        let gx = px + (self.cell_width as f32 - glyph.width as f32) / 2.0 + glyph.xmin as f32;
        let gy = py + self.font.baseline - (glyph.height as f32 + glyph.ymin as f32);
        self.quad(
            [gx, gy, glyph.width as f32, glyph.height as f32],
            [
                glyph.x as f32 / ATLAS_SIZE as f32,
                glyph.y as f32 / ATLAS_SIZE as f32,
                (glyph.x + glyph.width) as f32 / ATLAS_SIZE as f32,
                (glyph.y + glyph.height) as f32 / ATLAS_SIZE as f32,
            ],
            fg,
            1.0,
        );
        if cell.style.bold {
            self.quad(
                [gx + 1.0, gy, glyph.width as f32, glyph.height as f32],
                [
                    glyph.x as f32 / ATLAS_SIZE as f32,
                    glyph.y as f32 / ATLAS_SIZE as f32,
                    (glyph.x + glyph.width) as f32 / ATLAS_SIZE as f32,
                    (glyph.y + glyph.height) as f32 / ATLAS_SIZE as f32,
                ],
                fg,
                1.0,
            );
        }
        if cell.style.underline {
            self.rect(
                px,
                py + self.cell_height as f32 - 2.0,
                self.cell_width as f32,
                1.0,
                fg,
            );
        }
    }

    fn ensure_glyph(&mut self, ch: char) -> Glyph {
        if let Some(glyph) = self.glyphs.get(&ch) {
            return *glyph;
        }
        let (metrics, bitmap) = self.font.rasterize(ch);
        let width = metrics.width as u32;
        let height = metrics.height as u32;
        if self.pen_x + width + 1 >= ATLAS_SIZE {
            self.pen_x = 1;
            self.pen_y += self.row_height + 1;
            self.row_height = 0;
        }
        if self.pen_y + height + 1 >= ATLAS_SIZE {
            self.glyphs.clear();
            self.pen_x = 1;
            self.pen_y = 1;
            self.row_height = 0;
        }
        let glyph = Glyph {
            x: self.pen_x,
            y: self.pen_y,
            width,
            height,
            xmin: metrics.xmin,
            ymin: metrics.ymin,
        };
        if width > 0 && height > 0 {
            self.queue.write_texture(
                wgpu::ImageCopyTexture {
                    texture: &self.atlas,
                    mip_level: 0,
                    origin: wgpu::Origin3d {
                        x: glyph.x,
                        y: glyph.y,
                        z: 0,
                    },
                    aspect: wgpu::TextureAspect::All,
                },
                &bitmap,
                wgpu::ImageDataLayout {
                    offset: 0,
                    bytes_per_row: Some(width),
                    rows_per_image: Some(height),
                },
                wgpu::Extent3d {
                    width,
                    height,
                    depth_or_array_layers: 1,
                },
            );
        }
        self.pen_x += width + 1;
        self.row_height = self.row_height.max(height);
        self.glyphs.insert(ch, glyph);
        glyph
    }

    fn text(&mut self, x: f32, y: f32, text: &str, color: [f32; 4]) {
        let mut px = x;
        for ch in text.chars() {
            let glyph = self.ensure_glyph(ch);
            if glyph.width > 0 && glyph.height > 0 {
                self.quad(
                    [
                        px + glyph.xmin as f32,
                        y + self.font.baseline - (glyph.height as f32 + glyph.ymin as f32),
                        glyph.width as f32,
                        glyph.height as f32,
                    ],
                    [
                        glyph.x as f32 / ATLAS_SIZE as f32,
                        glyph.y as f32 / ATLAS_SIZE as f32,
                        (glyph.x + glyph.width) as f32 / ATLAS_SIZE as f32,
                        (glyph.y + glyph.height) as f32 / ATLAS_SIZE as f32,
                    ],
                    color,
                    1.0,
                );
            }
            px += self.cell_width as f32;
        }
    }

    fn draw_settings(&mut self, lines: Vec<String>) {
        let margin = 24.0;
        let panel_width = (self.size.width as f32 - margin * 2.0).clamp(1.0, 720.0);
        let line_height = self.cell_height as f32 + 8.0;
        let panel_height = (lines.len() as f32 * line_height + 32.0)
            .min(self.size.height as f32 - margin * 2.0)
            .max(1.0);
        let x = (self.size.width as f32 - panel_width) / 2.0;
        let y = (self.size.height as f32 - panel_height) / 2.0;
        self.rect(x, y, panel_width, panel_height, [0.10, 0.12, 0.16, 0.98]);
        self.rect(x, y, panel_width, 1.0, [0.34, 0.43, 0.55, 1.0]);
        let text_x = x + 18.0;
        for (index, line) in lines.iter().enumerate() {
            let color = if index == 0 {
                [0.73, 0.84, 0.96, 1.0]
            } else if line.starts_with('>') {
                [0.63, 0.84, 1.0, 1.0]
            } else {
                [0.82, 0.86, 0.92, 1.0]
            };
            self.text(text_x, y + 16.0 + index as f32 * line_height, line, color);
        }
    }

    fn draw_notice(&mut self, notice: &str) {
        let width = (notice.chars().count() as f32 * self.cell_width as f32 + 20.0)
            .min(self.size.width as f32 - self.padding * 2.0);
        let height = self.cell_height as f32 + 12.0;
        let x = self.padding;
        let y = self.size.height as f32 - height - self.padding;
        self.rect(x, y, width, height, [0.13, 0.17, 0.22, 0.98]);
        self.text(x + 10.0, y + 6.0, notice, [0.74, 0.86, 0.95, 1.0]);
    }

    fn rect(&mut self, x: f32, y: f32, width: f32, height: f32, color: [f32; 4]) {
        self.quad(
            [x, y, width, height],
            [
                0.5 / ATLAS_SIZE as f32,
                0.5 / ATLAS_SIZE as f32,
                0.5 / ATLAS_SIZE as f32,
                0.5 / ATLAS_SIZE as f32,
            ],
            color,
            0.0,
        );
    }

    fn quad(&mut self, rect: [f32; 4], uv: [f32; 4], color: [f32; 4], textured: f32) {
        let [x, y, width, height] = rect;
        let sx = self.size.width.max(1) as f32;
        let sy = self.size.height.max(1) as f32;
        let ndc = |px: f32, py: f32| [px / sx * 2.0 - 1.0, 1.0 - py / sy * 2.0];
        let points = [
            (ndc(x, y), [uv[0], uv[1]]),
            (ndc(x + width, y), [uv[2], uv[1]]),
            (ndc(x + width, y + height), [uv[2], uv[3]]),
            (ndc(x, y), [uv[0], uv[1]]),
            (ndc(x + width, y + height), [uv[2], uv[3]]),
            (ndc(x, y + height), [uv[0], uv[3]]),
        ];
        self.vertices
            .extend(points.into_iter().map(|(position, uv)| Vertex {
                position,
                uv,
                color,
                textured,
            }));
    }
}

fn color(color: Color, foreground: bool) -> [f32; 4] {
    match color {
        Color::Default if foreground => [0.82, 0.86, 0.92, 1.0],
        Color::Default => [0.0, 0.0, 0.0, 0.0],
        Color::Rgb(r, g, b) => [r as f32 / 255.0, g as f32 / 255.0, b as f32 / 255.0, 1.0],
        Color::Indexed(index) => {
            let base = [
                [0.10, 0.12, 0.15],
                [0.84, 0.30, 0.34],
                [0.48, 0.72, 0.50],
                [0.88, 0.68, 0.36],
                [0.38, 0.58, 0.82],
                [0.68, 0.48, 0.78],
                [0.38, 0.72, 0.75],
                [0.78, 0.82, 0.87],
                [0.32, 0.36, 0.42],
                [0.94, 0.42, 0.45],
                [0.58, 0.82, 0.60],
                [0.96, 0.76, 0.44],
                [0.50, 0.68, 0.94],
                [0.80, 0.58, 0.88],
                [0.52, 0.82, 0.84],
                [0.92, 0.94, 0.97],
            ];
            if index < 16 {
                let c = base[index as usize];
                [c[0], c[1], c[2], 1.0]
            } else if index < 232 {
                let n = index - 16;
                let step = |v: u8| {
                    if v == 0 {
                        0.0
                    } else {
                        (55.0 + v as f32 * 40.0) / 255.0
                    }
                };
                [step(n / 36), step((n / 6) % 6), step(n % 6), 1.0]
            } else {
                let gray = (8.0 + (index - 232) as f32 * 10.0) / 255.0;
                [gray, gray, gray, 1.0]
            }
        }
    }
}

fn select_present_mode(modes: &[wgpu::PresentMode]) -> Option<wgpu::PresentMode> {
    [
        wgpu::PresentMode::AutoVsync,
        wgpu::PresentMode::Fifo,
        wgpu::PresentMode::Mailbox,
        wgpu::PresentMode::Immediate,
    ]
    .into_iter()
    .find(|preferred| modes.contains(preferred))
    .or_else(|| modes.first().copied())
}

const SHADER: &str = r#"
struct Out { @builtin(position) position: vec4<f32>, @location(0) uv: vec2<f32>, @location(1) color: vec4<f32>, @location(2) textured: f32 };
@group(0) @binding(0) var atlas: texture_2d<f32>;
@group(0) @binding(1) var atlas_sampler: sampler;
@vertex fn vs_main(@location(0) position: vec2<f32>, @location(1) uv: vec2<f32>, @location(2) color: vec4<f32>, @location(3) textured: f32) -> Out {
    var out: Out;
    out.position = vec4<f32>(position, 0.0, 1.0);
    out.uv = uv; out.color = color; out.textured = textured;
    return out;
}
@fragment fn fs_main(in: Out) -> @location(0) vec4<f32> {
    let coverage = pow(textureSample(atlas, atlas_sampler, in.uv).r, 0.85);
    let alpha = select(1.0, coverage, in.textured > 0.5);
    return vec4<f32>(in.color.rgb, in.color.a * alpha);
}
"#;
