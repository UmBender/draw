// The pixel shader of the feathered pipeline: the HLSL port of
// FEATHERED_FRAGMENT_SOURCE in src/gpu/gl.rs (ADR-T173-1, ADR-T189-1).
// The alpha is also multiplied by the coverage of the edge distance in
// pixels (`edge`, positive inside). Compiled offline:
//   fxc /nologo /O3 /T ps_4_0 /E main /Fo feathered.ps.dxbc feathered.ps.hlsl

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
    float coverage = saturate(input.edge + 0.5);
    return tex.Sample(sampler0, input.uv) * input.color * float4(1.0, 1.0, 1.0, coverage);
}
