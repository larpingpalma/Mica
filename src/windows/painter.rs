//! Draws what egui laid out, with Direct3D 11.
//!
//! The picture is handed to Windows through DirectComposition, which keeps it see-through, so
//! the frosted glass behind the window shows. OpenGL leaves that to the graphics driver, and
//! some drivers then show an empty window.

use egui::epaint::{ImageData, ImageDelta, Primitive, Vertex};
use egui::{
    ClippedPrimitive, Rect, TextureFilter, TextureId, TextureOptions, TextureWrapMode,
    TexturesDelta,
};
use std::collections::HashMap;
use std::mem::{offset_of, size_of, size_of_val};
use windows::Win32::Foundation::{HMODULE, HWND, RECT};
use windows::Win32::Graphics::Direct3D::Fxc::D3DCompile;
use windows::Win32::Graphics::Direct3D::{
    D3D_DRIVER_TYPE_HARDWARE, D3D_DRIVER_TYPE_WARP, D3D_PRIMITIVE_TOPOLOGY_TRIANGLELIST, ID3DBlob,
};
use windows::Win32::Graphics::Direct3D11::*;
use windows::Win32::Graphics::DirectComposition::{
    DCompositionCreateDevice, IDCompositionDevice, IDCompositionTarget, IDCompositionVisual,
};
use windows::Win32::Graphics::Dxgi::Common::{
    DXGI_ALPHA_MODE_PREMULTIPLIED, DXGI_FORMAT_B8G8R8A8_UNORM, DXGI_FORMAT_R8G8B8A8_UNORM,
    DXGI_FORMAT_R32_UINT, DXGI_FORMAT_R32G32_FLOAT, DXGI_FORMAT_UNKNOWN, DXGI_SAMPLE_DESC,
};
use windows::Win32::Graphics::Dxgi::{
    DXGI_PRESENT, DXGI_SCALING_STRETCH, DXGI_SWAP_CHAIN_DESC1, DXGI_SWAP_CHAIN_FLAG,
    DXGI_SWAP_EFFECT_FLIP_DISCARD, DXGI_USAGE_RENDER_TARGET_OUTPUT, IDXGIDevice1, IDXGIFactory2,
    IDXGISwapChain1,
};
use windows::core::{Interface, PCSTR, Result, s};

/// The largest texture that every graphics card with Direct3D 10 or later can hold.
pub const MAX_TEXTURE_SIDE: usize = 8192;

/// egui's colours are premultiplied and mixed as they are, without converting to linear light.
const SHADER: &str = r"
cbuffer Screen : register(b0) { float2 screen; float2 unused; };
Texture2D picture : register(t0);
SamplerState filtered : register(s0);

struct Point {
    float4 position : SV_Position;
    float4 color : COLOR;
    float2 uv : TEXCOORD;
};

Point corner(float2 position : POSITION, float2 uv : TEXCOORD, float4 color : COLOR) {
    Point result;
    result.position = float4(
        2 * position.x / screen.x - 1, 1 - 2 * position.y / screen.y, 0, 1);
    result.color = color;
    result.uv = uv;
    return result;
}

float4 pixel(Point at) : SV_Target {
    float4 color = at.color * picture.Sample(filtered, at.uv);
    // A little noise keeps soft shadows free of visible steps.
    float noise = frac(52.9829189 * frac(dot(at.position.xy, float2(0.06711056, 0.00583715))));
    color.rgb += (noise - 0.5) * 0.95 / 255;
    return color;
}";

struct Texture {
    texture: ID3D11Texture2D,
    view: ID3D11ShaderResourceView,
    sampler: ID3D11SamplerState,
}

pub struct Painter {
    device: ID3D11Device,
    context: ID3D11DeviceContext,
    chain: IDXGISwapChain1,
    size: [u32; 2],
    canvas: Option<ID3D11RenderTargetView>,

    vertex_shader: ID3D11VertexShader,
    pixel_shader: ID3D11PixelShader,
    layout: ID3D11InputLayout,
    blend: ID3D11BlendState,
    rasterizer: ID3D11RasterizerState,
    screen: ID3D11Buffer,
    vertices: Stream,
    indices: Stream,
    textures: HashMap<TextureId, Texture>,
    samplers: HashMap<TextureOptions, ID3D11SamplerState>,

    /// These put the picture on the window for as long as they exist.
    _composition: (
        IDCompositionDevice,
        IDCompositionTarget,
        IDCompositionVisual,
    ),
}

impl Painter {
    pub fn new(hwnd: isize) -> Result<Self> {
        let (device, context) = create_device()?;
        let dxgi: IDXGIDevice1 = device.cast()?;
        unsafe {
            // Never queue up frames, so nothing lags behind the mouse.
            dxgi.SetMaximumFrameLatency(1)?;
            let factory: IDXGIFactory2 = dxgi.GetAdapter()?.GetParent()?;
            let chain = factory.CreateSwapChainForComposition(
                &device,
                &DXGI_SWAP_CHAIN_DESC1 {
                    Width: 1,
                    Height: 1,
                    Format: DXGI_FORMAT_B8G8R8A8_UNORM,
                    SampleDesc: ONE_SAMPLE,
                    BufferUsage: DXGI_USAGE_RENDER_TARGET_OUTPUT,
                    BufferCount: 2,
                    Scaling: DXGI_SCALING_STRETCH,
                    SwapEffect: DXGI_SWAP_EFFECT_FLIP_DISCARD,
                    AlphaMode: DXGI_ALPHA_MODE_PREMULTIPLIED,
                    ..Default::default()
                },
                None,
            )?;

            let composition: IDCompositionDevice = DCompositionCreateDevice(None)?;
            let target = composition.CreateTargetForHwnd(HWND(hwnd as *mut _), true)?;
            let visual = composition.CreateVisual()?;
            visual.SetContent(&chain)?;
            target.SetRoot(&visual)?;
            composition.Commit()?;

            let corner = compile(s!("corner"), s!("vs_4_0"))?;
            let pixel = compile(s!("pixel"), s!("ps_4_0"))?;
            Ok(Self {
                vertex_shader: created(|out| {
                    device.CreateVertexShader(bytes(&corner), None, Some(out))
                })?,
                pixel_shader: created(|out| {
                    device.CreatePixelShader(bytes(&pixel), None, Some(out))
                })?,
                layout: created(|out| {
                    device.CreateInputLayout(&vertex_layout(), bytes(&corner), Some(out))
                })?,
                blend: created(|out| device.CreateBlendState(&blending(), Some(out)))?,
                rasterizer: created(|out| {
                    let desc = D3D11_RASTERIZER_DESC {
                        FillMode: D3D11_FILL_SOLID,
                        CullMode: D3D11_CULL_NONE,
                        DepthClipEnable: true.into(),
                        ScissorEnable: true.into(),
                        ..Default::default()
                    };
                    device.CreateRasterizerState(&desc, Some(out))
                })?,
                screen: created(|out| {
                    let desc = D3D11_BUFFER_DESC {
                        ByteWidth: size_of::<[f32; 4]>() as u32,
                        Usage: D3D11_USAGE_DEFAULT,
                        BindFlags: D3D11_BIND_CONSTANT_BUFFER.0 as u32,
                        ..Default::default()
                    };
                    device.CreateBuffer(&desc, None, Some(out))
                })?,
                vertices: Stream::new(D3D11_BIND_VERTEX_BUFFER),
                indices: Stream::new(D3D11_BIND_INDEX_BUFFER),
                textures: HashMap::new(),
                samplers: HashMap::new(),
                size: [1, 1],
                canvas: None,
                chain,
                context,
                device,
                _composition: (composition, target, visual),
            })
        }
    }

    /// Show a frame. `size` is in pixels. An error means that the graphics driver lost
    /// everything, and that a new painter is needed.
    pub fn paint(
        &mut self,
        size: [u32; 2],
        pixels_per_point: f32,
        primitives: &[ClippedPrimitive],
        textures: &mut TexturesDelta,
    ) -> Result<()> {
        let result = self.draw(size, pixels_per_point, primitives, textures);
        for id in &textures.free {
            self.textures.remove(id);
        }
        textures.clear();
        result?;
        unsafe { self.chain.Present(1, DXGI_PRESENT(0)).ok() }
    }

    fn draw(
        &mut self,
        size: [u32; 2],
        pixels_per_point: f32,
        primitives: &[ClippedPrimitive],
        textures: &TexturesDelta,
    ) -> Result<()> {
        for (id, deltas) in &textures.set {
            for delta in deltas {
                self.set_texture(*id, delta)?;
            }
        }

        let meshes = || {
            primitives.iter().filter_map(|p| match &p.primitive {
                Primitive::Mesh(mesh) => Some((p.clip_rect, mesh)),
                // Mica uses neither custom painting nor other windows inside of its own.
                Primitive::Callback(_) | Primitive::Clear(_) => None,
            })
        };
        let vertices = self.vertices.fill(
            &self.device,
            &self.context,
            meshes().map(|(_, mesh)| mesh.vertices.as_slice()),
        )?;
        let indices = self.indices.fill(
            &self.device,
            &self.context,
            meshes().map(|(_, mesh)| mesh.indices.as_slice()),
        )?;

        let canvas = self.canvas(size)?;
        let [width, height] = size.map(|side| side as f32);
        let context = &self.context;
        unsafe {
            context.ClearRenderTargetView(&canvas, &[0.0; 4]);
            context.OMSetRenderTargets(Some(&[Some(canvas)]), None);
            context.OMSetBlendState(&self.blend, None, u32::MAX);
            context.RSSetState(&self.rasterizer);
            context.RSSetViewports(Some(&[D3D11_VIEWPORT {
                Width: width,
                Height: height,
                MaxDepth: 1.0,
                ..Default::default()
            }]));

            let screen = [
                width / pixels_per_point,
                height / pixels_per_point,
                0.0,
                0.0,
            ];
            context.UpdateSubresource(&self.screen, 0, None, screen.as_ptr().cast(), 0, 0);
            context.VSSetConstantBuffers(0, Some(&[Some(self.screen.clone())]));
            context.VSSetShader(&self.vertex_shader, None);
            context.PSSetShader(&self.pixel_shader, None);

            context.IASetInputLayout(&self.layout);
            context.IASetPrimitiveTopology(D3D_PRIMITIVE_TOPOLOGY_TRIANGLELIST);
            let stride = size_of::<Vertex>() as u32;
            context.IASetVertexBuffers(0, 1, Some(&vertices), Some(&stride), Some(&0));
            context.IASetIndexBuffer(indices.as_ref(), DXGI_FORMAT_R32_UINT, 0);

            let (mut first_index, mut first_vertex) = (0, 0);
            for (clip, mesh) in meshes() {
                let count = mesh.indices.len() as u32;
                if let Some(texture) = self.textures.get(&mesh.texture_id)
                    && let Some(clip) = scissor(clip, pixels_per_point, size)
                {
                    context.RSSetScissorRects(Some(&[clip]));
                    context.PSSetShaderResources(0, Some(&[Some(texture.view.clone())]));
                    context.PSSetSamplers(0, Some(&[Some(texture.sampler.clone())]));
                    context.DrawIndexed(count, first_index, first_vertex);
                }
                first_index += count;
                first_vertex += mesh.vertices.len() as i32;
            }
        }
        Ok(())
    }

    /// What to draw on, in the size of the window.
    fn canvas(&mut self, size: [u32; 2]) -> Result<ID3D11RenderTargetView> {
        if self.size != size {
            self.canvas = None;
            unsafe {
                // The old size can't go away while it is still set as the target.
                self.context.ClearState();
                self.chain.ResizeBuffers(
                    0,
                    size[0],
                    size[1],
                    DXGI_FORMAT_UNKNOWN,
                    DXGI_SWAP_CHAIN_FLAG(0),
                )?;
            }
            self.size = size;
        }
        if let Some(canvas) = &self.canvas {
            return Ok(canvas.clone());
        }
        let canvas = unsafe {
            let buffer: ID3D11Texture2D = self.chain.GetBuffer(0)?;
            created(|out| self.device.CreateRenderTargetView(&buffer, None, Some(out)))?
        };
        Ok(self.canvas.insert(canvas).clone())
    }

    fn set_texture(&mut self, id: TextureId, delta: &ImageDelta) -> Result<()> {
        let ImageData::Color(image) = &delta.image;
        let [width, height] = image.resolution().map(|side| side as u32);
        let pixels = image.pixels().as_ptr().cast();
        let pitch = width * 4;
        if width == 0 || height == 0 {
            return Ok(());
        }

        if let Some([x, y]) = delta.pos {
            if let Some(texture) = self.textures.get(&id) {
                let (left, top) = (x as u32, y as u32);
                let area = D3D11_BOX {
                    left,
                    top,
                    front: 0,
                    right: left + width,
                    bottom: top + height,
                    back: 1,
                };
                unsafe {
                    self.context.UpdateSubresource(
                        &texture.texture,
                        0,
                        Some(&area),
                        pixels,
                        pitch,
                        0,
                    );
                }
            }
            return Ok(());
        }

        let desc = D3D11_TEXTURE2D_DESC {
            Width: width,
            Height: height,
            MipLevels: 1,
            ArraySize: 1,
            Format: DXGI_FORMAT_R8G8B8A8_UNORM,
            SampleDesc: ONE_SAMPLE,
            Usage: D3D11_USAGE_DEFAULT,
            BindFlags: D3D11_BIND_SHADER_RESOURCE.0 as u32,
            ..Default::default()
        };
        let data = D3D11_SUBRESOURCE_DATA {
            pSysMem: pixels,
            SysMemPitch: pitch,
            SysMemSlicePitch: 0,
        };
        let device = &self.device;
        let texture: ID3D11Texture2D =
            created(|out| unsafe { device.CreateTexture2D(&desc, Some(&data), Some(out)) })?;
        let view =
            created(|out| unsafe { device.CreateShaderResourceView(&texture, None, Some(out)) })?;
        let sampler = self.sampler(delta.options)?;
        self.textures.insert(
            id,
            Texture {
                texture,
                view,
                sampler,
            },
        );
        Ok(())
    }

    fn sampler(&mut self, options: TextureOptions) -> Result<ID3D11SamplerState> {
        if let Some(sampler) = self.samplers.get(&options) {
            return Ok(sampler.clone());
        }
        let is_linear = |filter| filter == TextureFilter::Linear;
        let filter = match (
            is_linear(options.minification),
            is_linear(options.magnification),
        ) {
            (true, true) => D3D11_FILTER_MIN_MAG_LINEAR_MIP_POINT,
            (true, false) => D3D11_FILTER_MIN_LINEAR_MAG_MIP_POINT,
            (false, true) => D3D11_FILTER_MIN_POINT_MAG_LINEAR_MIP_POINT,
            (false, false) => D3D11_FILTER_MIN_MAG_MIP_POINT,
        };
        let wrap = match options.wrap_mode {
            TextureWrapMode::ClampToEdge => D3D11_TEXTURE_ADDRESS_CLAMP,
            TextureWrapMode::Repeat => D3D11_TEXTURE_ADDRESS_WRAP,
            TextureWrapMode::MirroredRepeat => D3D11_TEXTURE_ADDRESS_MIRROR,
        };
        let desc = D3D11_SAMPLER_DESC {
            Filter: filter,
            AddressU: wrap,
            AddressV: wrap,
            AddressW: wrap,
            ComparisonFunc: D3D11_COMPARISON_NEVER,
            MaxLOD: f32::MAX,
            ..Default::default()
        };
        let device = &self.device;
        let sampler: ID3D11SamplerState =
            created(|out| unsafe { device.CreateSamplerState(&desc, Some(out)) })?;
        self.samplers.insert(options, sampler.clone());
        Ok(sampler)
    }
}

const ONE_SAMPLE: DXGI_SAMPLE_DESC = DXGI_SAMPLE_DESC {
    Count: 1,
    Quality: 0,
};

/// The graphics card, or the slower one built into Windows where there is no usable card.
fn create_device() -> Result<(ID3D11Device, ID3D11DeviceContext)> {
    let create = |kind| {
        let (mut device, mut context) = (None, None);
        unsafe {
            D3D11CreateDevice(
                None,
                kind,
                HMODULE::default(),
                D3D11_CREATE_DEVICE_BGRA_SUPPORT,
                None,
                D3D11_SDK_VERSION,
                Some(&mut device),
                None,
                Some(&mut context),
            )?;
        }
        device.zip(context).ok_or_else(windows::core::Error::empty)
    };
    create(D3D_DRIVER_TYPE_HARDWARE).or_else(|_| create(D3D_DRIVER_TYPE_WARP))
}

/// Direct3D returns new objects through a pointer.
fn created<T>(create: impl FnOnce(&mut Option<T>) -> Result<()>) -> Result<T> {
    let mut object = None;
    create(&mut object)?;
    object.ok_or_else(windows::core::Error::empty)
}

fn compile(entry: PCSTR, target: PCSTR) -> Result<ID3DBlob> {
    let mut code = None;
    unsafe {
        D3DCompile(
            SHADER.as_ptr().cast(),
            SHADER.len(),
            None,
            None,
            None,
            entry,
            target,
            0,
            0,
            &mut code,
            None,
        )?;
    }
    code.ok_or_else(windows::core::Error::empty)
}

fn bytes(blob: &ID3DBlob) -> &[u8] {
    unsafe { std::slice::from_raw_parts(blob.GetBufferPointer().cast(), blob.GetBufferSize()) }
}

fn vertex_layout() -> [D3D11_INPUT_ELEMENT_DESC; 3] {
    [
        (
            s!("POSITION"),
            DXGI_FORMAT_R32G32_FLOAT,
            offset_of!(Vertex, pos),
        ),
        (
            s!("TEXCOORD"),
            DXGI_FORMAT_R32G32_FLOAT,
            offset_of!(Vertex, uv),
        ),
        (
            s!("COLOR"),
            DXGI_FORMAT_R8G8B8A8_UNORM,
            offset_of!(Vertex, color),
        ),
    ]
    .map(|(name, format, offset)| D3D11_INPUT_ELEMENT_DESC {
        SemanticName: name,
        Format: format,
        AlignedByteOffset: offset as u32,
        InputSlotClass: D3D11_INPUT_PER_VERTEX_DATA,
        ..Default::default()
    })
}

fn blending() -> D3D11_BLEND_DESC {
    let mut desc = D3D11_BLEND_DESC::default();
    desc.RenderTarget[0] = D3D11_RENDER_TARGET_BLEND_DESC {
        BlendEnable: true.into(),
        SrcBlend: D3D11_BLEND_ONE,
        DestBlend: D3D11_BLEND_INV_SRC_ALPHA,
        BlendOp: D3D11_BLEND_OP_ADD,
        SrcBlendAlpha: D3D11_BLEND_ONE,
        DestBlendAlpha: D3D11_BLEND_INV_SRC_ALPHA,
        BlendOpAlpha: D3D11_BLEND_OP_ADD,
        RenderTargetWriteMask: D3D11_COLOR_WRITE_ENABLE_ALL.0 as u8,
    };
    desc
}

/// The visible part of `clip` in pixels, or `None` if nothing of it is visible.
fn scissor(clip: Rect, pixels_per_point: f32, [width, height]: [u32; 2]) -> Option<RECT> {
    let to_pixel = |at: f32, limit: u32| {
        let limit = limit as f32;
        (at * pixels_per_point).round().clamp(0.0, limit) as i32
    };
    let rect = RECT {
        left: to_pixel(clip.left(), width),
        top: to_pixel(clip.top(), height),
        right: to_pixel(clip.right(), width),
        bottom: to_pixel(clip.bottom(), height),
    };
    (rect.left < rect.right && rect.top < rect.bottom).then_some(rect)
}

/// A buffer that is filled anew for every frame and grows when it has to.
struct Stream {
    kind: D3D11_BIND_FLAG,
    capacity: usize,
    buffer: Option<ID3D11Buffer>,
}

impl Stream {
    fn new(kind: D3D11_BIND_FLAG) -> Self {
        Self {
            kind,
            capacity: 0,
            buffer: None,
        }
    }

    /// Store all parts one after another.
    fn fill<'a, T: Copy + 'a>(
        &mut self,
        device: &ID3D11Device,
        context: &ID3D11DeviceContext,
        parts: impl Iterator<Item = &'a [T]> + Clone,
    ) -> Result<Option<ID3D11Buffer>> {
        let needed: usize = parts.clone().map(size_of_val).sum();
        if needed > self.capacity || self.buffer.is_none() {
            let capacity = needed.next_power_of_two().max(64 * 1024);
            let desc = D3D11_BUFFER_DESC {
                ByteWidth: capacity as u32,
                Usage: D3D11_USAGE_DYNAMIC,
                BindFlags: self.kind.0 as u32,
                CPUAccessFlags: D3D11_CPU_ACCESS_WRITE.0 as u32,
                ..Default::default()
            };
            let buffer = created(|out| unsafe { device.CreateBuffer(&desc, None, Some(out)) })?;
            self.buffer = Some(buffer);
            self.capacity = capacity;
        }
        if let Some(buffer) = &self.buffer {
            let mut mapped = D3D11_MAPPED_SUBRESOURCE::default();
            unsafe {
                context.Map(buffer, 0, D3D11_MAP_WRITE_DISCARD, 0, Some(&mut mapped))?;
                let mut target = mapped.pData.cast::<T>();
                for part in parts {
                    std::ptr::copy_nonoverlapping(part.as_ptr(), target, part.len());
                    target = target.add(part.len());
                }
                context.Unmap(buffer, 0);
            }
        }
        Ok(self.buffer.clone())
    }
}
