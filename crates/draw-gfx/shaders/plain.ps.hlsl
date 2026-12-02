// The pixel shader of the alpha and opaque pipelines: the HLSL port of
// FRAGMENT_SOURCE in src/gpu/gl.rs (ADR-T189-1). Compiled offline:
//   fxc /nologo /O3 /T ps_4_0 /E main /Fo plain.ps.dxbc plain.ps.hlsl

Texture2D tex : register(t0);
SamplerState sampler0 : register(s0);

struct Input
{
    float4 position : SV_Position;
    float2 uv : TEXCOORD0;
    float4 color : COLOR0;
    float edge : TEXCOORD1;
};

float4 main(Input input) : SV_Target
{
    return tex.Sample(sampler0, input.uv) * input.color;
}
