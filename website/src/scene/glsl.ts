/** The desk. It is only where light falls on it: the page is what lies under it, and this adds to that. */

export const DESK_VERT = /* glsl */ `
varying vec3 vWorld;
void main() {
  vec4 w = modelMatrix * vec4(position, 1.0);
  vWorld = w.xyz;
  gl_Position = projectionMatrix * viewMatrix * w;
}`;

export const DESK_FRAG = /* glsl */ `
precision highp float;
varying vec3 vWorld;
uniform vec3 uEye;
uniform float uTime;
uniform vec4 uPhone;      // x, z, cos, sin of its turn
uniform vec2 uHalf;       // half its width and length
uniform float uCorner;
uniform float uLift;      // how far it is off the desk
uniform vec2 uLean;       // which way the light goes when it is tilted
uniform vec3 uLeak;       // colour and strength of what gets out under it
uniform vec4 uWaves[4];   // when each began, how strong, x and z of where
uniform vec3 uKey;
uniform vec3 uOrb;
uniform vec3 uOrbLight;
uniform vec3 uScreenAt;
uniform vec2 uScreenHalf;
uniform vec3 uScreenLight;
uniform float uFade;      // how far out the desk goes on
uniform float uShadow;

float hash(vec2 p) { vec3 q = fract(vec3(p.xyx) * .1031); q += dot(q, q.yzx + 33.33); return fract((q.x + q.y) * q.z); }
float noise(vec2 p) {
  vec2 i = floor(p), f = fract(p); f = f * f * (3. - 2. * f);
  return mix(mix(hash(i), hash(i + vec2(1, 0)), f.x), mix(hash(i + vec2(0, 1)), hash(i + 1.), f.x), f.y);
}
float grain(vec2 p) {
  // Brushed along one side, as a stone or a lacquered top is.
  float a = noise(p * vec2(42., 190.)) * .5 + noise(p * vec2(95., 430.)) * .3;
  return a + noise(p * 14.) * .55 + noise(p * 33.) * .3;
}
float box(vec2 p, vec2 b, float r) { vec2 q = abs(p) - b + r; return length(max(q, 0.)) + min(max(q.x, q.y), 0.) - r; }
vec2 local(vec2 p) { vec2 d = p - uPhone.xy; return vec2(d.x * uPhone.z - d.y * uPhone.w, d.x * uPhone.w + d.y * uPhone.z); }
vec2 outward(vec2 l) { return vec2(l.x * uPhone.z + l.y * uPhone.w, -l.x * uPhone.w + l.y * uPhone.z); }

float wave(vec2 p, out vec2 slope) {
  float h = 0.; slope = vec2(0.);
  for (int i = 0; i < 4; i++) {
    float age = uTime - uWaves[i].x;
    if (uWaves[i].y <= 0. || age < 0. || age > 3.2) continue;
    vec2 d = p - uWaves[i].zw;
    float r = length(d) + 1e-4;
    float front = .30 + age * 1.75;
    float wide = .16 + age * .16;
    float env = exp(-pow((r - front) / wide, 2.)) * exp(-age * 1.15) * uWaves[i].y;
    float k = 34. - age * 6.;
    float s = sin((r - front) * k);
    h += s * env;
    slope += d / r * cos((r - front) * k) * env * k * .0052;
  }
  return h;
}

void main() {
  vec2 p = vWorld.xz;
  vec2 l = local(p);
  float sd = box(l, uHalf, uCorner);
  float e = .0022;
  vec2 g = vec2(box(l + vec2(e, 0), uHalf, uCorner) - box(l - vec2(e, 0), uHalf, uCorner), box(l + vec2(0, e), uHalf, uCorner) - box(l - vec2(0, e), uHalf, uCorner));
  // In the air it is seen from under itself, where the nearest side changes at once along the diagonals: there the direction turns
  // little by little, and in the middle there is none.
  vec2 in01 = l / uHalf;
  g = normalize(mix(normalize(g + 1e-6), normalize(in01 * in01 * in01 / uHalf + 1e-6), smoothstep(0., .04, uLift)) + 1e-6);
  g = outward(g) * smoothstep(-.3, .02, sd);

  float s0 = grain(p), sx = grain(p + vec2(.0016, 0.)), sz = grain(p + vec2(0., .0016));
  vec2 slope; wave(p, slope);
  float near = 1. - smoothstep(2.4, 7., length(vWorld - uEye) - 1.5);
  vec2 bump = vec2(sx - s0, sz - s0) * -.30 * near;
  vec3 n = normalize(vec3(bump.x - slope.x, 1., bump.y - slope.y));
  vec3 v = normalize(uEye - vWorld);
  float tone = .78 + .32 * s0;

  // What gets out under the phone: from its edge, a hair above the desk.
  float d = max(sd, 0.);
  float slit = .018 + uLift * .55;
  vec3 toEdge = normalize(vec3(-g.x * (d + .004), slit, -g.y * (d + .004)));
  float graze = max(dot(n, toEdge), 0.);
  float side = .72 + .5 * dot(g, normalize(vec2(-.5, .8)));
  float edge = (graze * (.030 + uLift * .4) / (d * d * 1.05 + d * .16 + .012 + uLift * .35) * .8 + .030 / (d * d + .075) * (.55 + .45 * n.y)) * side;
  // Lifted, the whole screen shines on the desk below it.
  float spread = .03 + uLift * 1.5;
  float pool = smoothstep(spread, -spread * .7, box(local(p - uLean * uLift * 1.4), uHalf * .96, uCorner)) * smoothstep(0., .10, uLift) / (1. + uLift * uLift * 5.);
  vec3 r = reflect(-v, n);
  float gloss = pow(max(dot(r, toEdge), 0.), 24.) * .55 / (1. + d * 5.);
  vec3 c = uLeak * tone * (edge * smoothstep(-.085, -.03, sd + uLift * 9.) + pool * 1.1 + gloss * smoothstep(0., .02, d));

  // A tall cold window far off, for the shapes to be there at all.
  float win = smoothstep(.20, .0, abs(r.x + .42)) * smoothstep(.12, .55, r.y) * smoothstep(1.02, .75, r.y);
  float rest = max(dot(n, normalize(vec3(-.55, .62, -.45))), 0.);
  c += uKey * tone * (.020 * rest + .30 * win * (.25 + 3.4 * length(slope)) + .5 * pow(max(dot(n - vec3(0., 1., 0.), vec3(-.6, 0., -.7)), 0.), 1.2));

  // The dot on its way.
  vec3 to = uOrb - vWorld;
  float far2 = dot(to, to);
  vec3 td = to / sqrt(far2);
  c += uOrbLight * tone * (max(dot(n, td), 0.) * .05 / (far2 + .012) + pow(max(dot(r, td), 0.), 60.) * .5 / (1. + far2 * 3.));

  // The computer's screen, as a few lamps side by side.
  if (uScreenLight.x + uScreenLight.y + uScreenLight.z > .001) {
    float lit = 0., shine = 0.;
    for (int i = 0; i < 5; i++) for (int j = 0; j < 3; j++) {
      vec3 at = uScreenAt + vec3((float(i) / 2. - 1.) * uScreenHalf.x * .9, (float(j) - 1.) * uScreenHalf.y * .85, 0.);
      vec3 q = at - vWorld; float q2 = dot(q, q); vec3 qd = q / sqrt(q2);
      lit += max(dot(n, qd), 0.) * max(qd.z * -1., 0.) / (q2 + .3);
    }
    // Its picture in the polished top.
    float t = (uScreenAt.z - vWorld.z) / min(r.z, -1e-3);
    vec3 hit = vWorld + r * t;
    vec2 off = (hit.xy - uScreenAt.xy) / uScreenHalf;
    float rough = .16 + .22 * clamp(t, 0., 3.);
    shine = smoothstep(1. + rough, 1. - rough, abs(off.x)) * smoothstep(1. + rough, 1. - rough, abs(off.y)) * pow(1. - max(dot(n, v), 0.), 2.4);
    c += uScreenLight * tone * (lit * .085 + shine * .38);
  }

  // The phone keeps the light off what is right under and beside it.
  float shade = mix(1., smoothstep(-.02, .16 + uLift * .8, sd), uShadow * (1. - clamp(uLift * 2., 0., .8)));
  c = mix(c, c * shade, step(dot(uLeak, vec3(1.)), .02));
  c *= smoothstep(uFade, uFade * .25, length(p));
  c = c / (1. + c * .55);
  c += (hash(gl_FragCoord.xy + fract(uTime) * 91.) - .5) * .010 * smoothstep(0., .02, c.g + c.r + c.b);
  gl_FragColor = vec4(max(c, 0.), clamp((1. - shade) * .8 * uShadow, 0., 1.) * 0.);
}`;
