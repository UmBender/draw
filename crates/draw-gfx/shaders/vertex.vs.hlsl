// The vertex shader of every Direct3D 11 pipeline: the HLSL port of
// VERTEX_SOURCE in src/gpu/gl.rs (ADR-T189-1). Compiled offline:
//   fxc /nologo /O3 /T vs_4_0 /E main /Fo vertex.vs.dxbc vertex.vs.hlsl
// `flip` is +1 for the window and -1 for a render target, so a target
// stores its rows bottom first, as on GL.

cbuffer Frame : register(b0)
{
    float2 view;
    float2 origin;
    float scale;
    float flip;
    float2 unused;
};

struct Input
{
    float2 pos : POSITION;
    float2 uv : TEXCOORD0;
    float4 color : COLOR0;
};

struct Output
{
    float4 position : SV_Position;
    float2 uv : TEXCOORD0;
    float4 color : COLOR0;
    float edge : TEXCOORD1;
};

Output main(Input input)
{
    Output output;
    output.uv = input.uv;
    output.color = input.color;
    output.edge = input.uv.x * scale;
    float2 p = (input.pos - origin) * scale;
    float y = 1.0 - p.y / view.y * 2.0;
    output.position = float4(p.x / view.x * 2.0 - 1.0, y * flip, 0.0, 1.0);
    return output;
}
