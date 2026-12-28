// Desenha um sprite de um sprite sheet: um quadrado de 4 vértices (triangle
// strip), com rotação em quartos de volta e espelho.

// Vai junto com cada comando de desenho, sem buffers. Igual ao `Draw` do
// `overlay.rs` (e, do `pos` em diante, ao `Instance` do `scene.rs`).
struct Draw {
    // Canto superior esquerdo deste monitor na área virtual, e seu tamanho.
    origin: vec2<f32>,
    viewport: vec2<f32>,
    pos: vec2<f32>,
    size: vec2<f32>,
    uv: vec4<f32>,
    turns: u32,
    flip: u32,
    angle: f32,
    alpha: f32,
};

var<immediate> in: Draw;
@group(0) @binding(0) var sheet: texture_2d<f32>;
@group(0) @binding(1) var sheet_sampler: sampler;

struct VsOut {
    @builtin(position) clip: vec4<f32>,
    @location(0) tex: vec2<f32>,
    @location(1) alpha: f32,
};

@vertex
fn vs_main(@builtin(vertex_index) vertex: u32) -> VsOut {
    // Canto do quadrado na tela: (0,0) em cima à esquerda, (1,1) embaixo à direita.
    let q = vec2<f32>(f32(vertex & 1u), f32((vertex >> 1u) & 1u));
    // Giro livre em torno do centro do quadrado.
    let half = in.size * 0.5;
    let local = (q - vec2<f32>(0.5)) * in.size;
    let c = cos(in.angle);
    let sn = sin(in.angle);
    let rotated = vec2<f32>(local.x * c - local.y * sn, local.x * sn + local.y * c);
    let px = in.pos + half + rotated - in.origin;

    // Ponto correspondente no sprite, girado no sentido horário.
    var s: vec2<f32>;
    switch in.turns {
        case 1u: { s = vec2<f32>(q.y, 1.0 - q.x); }        // pés na esquerda
        case 2u: { s = vec2<f32>(1.0 - q.x, 1.0 - q.y); }  // de cabeça para baixo
        case 3u: { s = vec2<f32>(1.0 - q.y, q.x); }        // pés na direita
        default: { s = q; }
    }
    if (in.flip != 0u) {
        s.x = 1.0 - s.x;
    }

    var out: VsOut;
    out.clip = vec4<f32>(
        px.x / in.viewport.x * 2.0 - 1.0,
        1.0 - px.y / in.viewport.y * 2.0,
        0.0,
        1.0,
    );
    out.tex = mix(in.uv.xy, in.uv.zw, s);
    out.alpha = in.alpha;
    return out;
}

@fragment
fn fs_main(v: VsOut) -> @location(0) vec4<f32> {
    let c = textureSample(sheet, sheet_sampler, v.tex);
    // A janela espera alfa pré-multiplicado; o PNG vem com alfa normal.
    let a = c.a * v.alpha;
    return vec4<f32>(c.rgb * a, a);
}
