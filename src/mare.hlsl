// A tela de bloqueio "Maré": o papel de parede refletido na água e o relógio de vidro em cima.
// Tudo é medido em uma tela imaginária de 819 de altura; assim o desenho é igual em qualquer tamanho.
Texture2D papel : register(t0);
Texture2D numeros : register(t1);   // distância até a borda dos números
Texture2D escrita : register(t2);   // a data
Texture2D cartao : register(t3);    // a música e a dica
SamplerState liso : register(s0);

cbuffer Dados : register(b0) {
    float4 tela;        // largura, altura, segundos, pixels de verdade em cada unidade
    float4 agua;        // altura da linha, balanço da borda, 1 = tela de bloqueio atrás dela, força das ondas
    float4 caixa;       // onde ficam os números
    float4 numero;      // meia grossura, quanto o vidro é claro, opacidade, quanto o papel de parede é claro
    float4 onde_data;
    float4 onde_cartao;
    float4 geral;       // opacidade do cartão, 1 = a janela pode ser transparente, recuo enquanto pede o PIN
    float4 pingos[6];   // x, y, idade, força
};

static const float LONGE = 60;

float3 foto(float2 p, float nivel) {
    p.y = abs(p.y);
    float2 q = clamp(p / tela.xy, .001, .999);
    [branch] if (nivel < 1.2) return papel.SampleLevel(liso, q, nivel).rgb;
    // nas versões pequenas da imagem, quatro amostras vizinhas escondem os degraus
    float2 d = .5 * exp2(nivel) / (tela.xy * tela.w);
    float3 c = papel.SampleLevel(liso, q + d, nivel).rgb + papel.SampleLevel(liso, q - d, nivel).rgb;
    d.y = -d.y;
    return (c + papel.SampleLevel(liso, q + d, nivel).rgb + papel.SampleLevel(liso, q - d, nivel).rgb) * .25;
}

float dist(float2 p) {
    float2 q = (p - caixa.xy) / max(caixa.zw, 1);
    if (any(q < 0) || any(q > 1) || caixa.z < 1) return LONGE;
    return numeros.SampleLevel(liso, q, 0).r * 128 - 64;
}

float4 figura(Texture2D t, float4 onde, float2 p, float nivel) {
    float2 q = (p - onde.xy) / max(onde.zw, 1);
    if (any(q < 0) || any(q > 1) || onde.z < 1) return 0;
    return t.SampleLevel(liso, q, nivel);
}

// tudo o que fica acima da água; `nivel` é o quanto está desfocado
float3 mundo(float2 p, float nivel) {
    float3 c = foto(p, nivel) * lerp(1, .80, numero.w);
    if (numero.z <= 0) return c;
    float d = dist(p), macio = .95 / tela.w + nivel * 3.2;
    float s = smoothstep(46, 0, dist(p - float2(0, 7)));
    c *= 1 - lerp(.30, .36, numero.w) * s * s * numero.z;
    if (d < macio) {
        float2 e = float2(1.5, 0);
        float2 n = float2(dist(p + e.xy) - dist(p - e.xy), dist(p + e.yx) - dist(p - e.yx));
        n /= max(length(n), .001);
        float k = saturate(1 + d / numero.x);          // 0 no miolo do traço, 1 na borda
        float2 dobra = n * k * k * k * numero.x * 1.7;
        float3 v;
        v.r = foto(p + dobra * 1.12, nivel + 2.2).r;
        v.g = foto(p + dobra, nivel + 2.2).g;
        v.b = foto(p + dobra * .88, nivel + 2.2).b;
        float a = saturate((p.y - caixa.y) / caixa.w);
        // sobre um pedaço claro, o vidro clareia menos e ganha sombra, para não virar papel branco
        float claro = max(numero.w, smoothstep(.45, .85, dot(v, float3(.299, .587, .114))));
        v = lerp(v * lerp(1.30, .98, claro) + .03, 1, numero.y * lerp(1, .36, a * a * .6 + a * .4) * lerp(1, .72, claro));
        float luz = dot(n, float2(-.447, -.894)), fio = smoothstep(.72, 1, k);
        v += fio * (max(luz, 0) * .75 + max(-luz, 0) * lerp(.30, -.10, claro)) + pow(max(luz, 0), 3) * k * k * .12;
        v -= (1 - fio) * max(-luz, 0) * k * lerp(.10, .30, claro);
        c = lerp(c, v, smoothstep(macio, -macio, d) * numero.z);
    }
    float4 t = figura(escrita, onde_data, p, nivel * 1.4) * numero.z * (1 - geral.z);
    return c * (1 - t.a) + t.rgb;
}

static const float2 RUMO[8] = {
    float2(.16, .99), float2(-.22, .97), float2(.31, .95), float2(-.40, .92),
    float2(.08, 1), float2(-.12, .99), float2(.52, .85), float2(-.05, 1)
};
static const float VEZES[8] = {2.3, 3.9, 6.1, 8.7, 13.1, 19.7, 5.1, 31};
static const float ALTA[8] = {.26, .24, .22, .17, .20, .17, .15, .12};

// inclinação da água em um ponto do plano: cristas compridas, de lado a lado
float2 onda(float2 m) {
    float2 g = 0;
    float t = tela.z;
    [unroll] for (int i = 0; i < 8; i++) {
        float x = dot(m, RUMO[i]) * VEZES[i] + t * (.50 + .30 * sqrt(VEZES[i])) + i * 1.7;
        g += RUMO[i] * ALTA[i] * cos(x + .9 * sin(m.x * (.9 + .35 * i) + t * .21 + i * 2.4));
    }
    return g * agua.w;
}

// os anéis que o mouse deixa na água
float2 aneis(float2 p) {
    float2 g = 0;
    [unroll] for (int i = 0; i < 6; i++) {
        float4 a = pingos[i];
        float2 v = p - a.xy;
        v.y *= 2.6;                                    // a água é vista de lado
        float r = length(v), frente = a.z * 230, x = (r - frente) / (26 + a.z * 22);
        g += v / max(r, 1) * exp(-x * x) * a.w * exp(-a.z * 1.3) * cos((r - frente) * .16);
    }
    return g;
}

void vertice(uint i : SV_VertexID, out float4 p : SV_Position) {
    // no sentido do relógio: ao contrário, a placa acharia que o triângulo está de costas
    p = float4(i == 2 ? 3 : -1, i == 1 ? 3 : -1, 0, 1);
}

float4 ponto(float4 lugar : SV_Position) : SV_Target {
    float2 p = lugar.xy / tela.w;
    float t = tela.z;
    float borda = agua.x + agua.y * (sin(p.x * .0061 + t * 2.1) * .55 + sin(p.x * .0137 - t * 2.9 + 1.3) * .30 + sin(p.x * .027 + t * 4.3) * .15);
    float3 c = 0;
    float solido = 1;
    if (p.y < borda) {
        if (agua.z > .5) c = mundo(p, geral.z * 3);
        else if (geral.y > .5) solido = 0;
        else c = foto(p, 0) * .6;
    } else {
        float s = min((p.y - borda) / (tela.y * .36), 1.3), z = 1 / (s + .085);
        float2 g = onda(float2((p.x - tela.x * .5) / tela.y * z * .62, z * 1.55)), a = aneis(p);
        float amp = lerp(1.5, 34, smoothstep(0, 1.05, s));
        float2 q = float2(p.x + g.x * amp * .9 + a.x * 30, borda - (p.y - borda) * 1.16 - g.y * amp - a.y * 44);
        q.y = min(q.y, borda - 1);
        float nivel = lerp(.05, 1.5, smoothstep(0, 1, s)) + geral.z * 2.2;
        float3 reflexo = agua.z > .5 ? mundo(q, nivel) : foto(q, nivel);
        float3 fundo = foto(float2(p.x, tela.y * .45), 7) * .13;
        c = lerp(fundo, reflexo, lerp(.90, .30, smoothstep(0, 1.1, s + g.y * .16)));
        c += foto(float2(p.x, tela.y * .2), 6) * pow(saturate((g.y * 1.1 + a.y * 1.5) / 1.3) * 1.3, 4) * lerp(.10, .55, s);
    }
    c *= 1 - .38 * geral.z;
    // o fio de luz onde a água encontra o ar
    float l = abs(p.y - borda), brilho = exp(-l * l * .45) * .42 + exp(-l * .09) * .07;
    c += float3(.85, .92, 1) * brilho;
    solido = max(solido, brilho * .6);
    float4 o = figura(cartao, onde_cartao, p, 0) * geral.x;
    return float4(c * (1 - o.a) + o.rgb, solido);
}
