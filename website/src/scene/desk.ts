// The desk at night: a phone lying face down, a light that gets out under it, and a computer beside it.
// Everything on it follows `state`, and the clock is given from outside, so the pages can scroll through it
// and the film can draw it one frame at a time.

import {
  ACESFilmicToneMapping, AdditiveBlending, BoxGeometry, BufferAttribute, CanvasTexture, CircleGeometry, Color, CustomBlending, CylinderGeometry, DoubleSide,
  ExtrudeGeometry, Group, type IUniform, LinearFilter, Mesh, MeshBasicMaterial, MeshPhysicalMaterial, MeshStandardMaterial, OneFactor, OneMinusSrcAlphaFactor, PerspectiveCamera,
  PlaneGeometry, PMREMGenerator, PointLight, Scene, ShaderMaterial, Shape, ShapeGeometry, Sprite, SpriteMaterial, SRGBColorSpace, type Texture, TorusGeometry, Vector2, Vector3, Vector4, WebGLRenderer,
} from "three";

import { DESK_FRAG, DESK_VERT } from "./glsl";

/** In decimetres: a phone of 72 by 152 mm, 8.6 mm thick. */
export const PHONE = { wide: 0.72, long: 1.52, thick: 0.086, corner: 0.115 };
export const SCREEN = { wide: 3.36, high: 2.1, y: 1.62, z: -2.35 };

export interface DeskState {
  phone: { x: number; z: number; turn: number; lift: number; pitch: number; roll: number; /** 0 lies on its face, 1 shows it. */ flip: number; glow: number };
  /** The light under it. */
  light: { r: number; g: number; b: number; power: number };
  /** How hard it buzzes right now. */
  buzz: number;
  orb: { x: number; y: number; z: number; power: number; size: number };
  screen: { power: number; /** How much of its picture shows. */ picture: number };
  key: number;
  camera: { x: number; y: number; z: number; atX: number; atY: number; atZ: number; fov: number; /** Moves the picture without turning the camera, in parts of the view. */ shiftX: number; shiftY: number };
}

export const restingState = (): DeskState => ({
  phone: { x: 0, z: 0, turn: 0.3, lift: 0, pitch: 0, roll: 0, flip: 0, glow: 0 },
  light: { r: 1, g: 1, b: 1, power: 0 },
  buzz: 0,
  orb: { x: 0, y: 0.05, z: 0, power: 0, size: 1 },
  screen: { power: 0, picture: 0 },
  key: 1,
  camera: { x: 0, y: 3.4, z: 2.6, atX: 0, atY: 0, atZ: 0, fov: 28, shiftX: 0, shiftY: 0 },
});

function rounded(wide: number, long: number, r: number): Shape {
  const [x, y] = [wide / 2, long / 2];
  const shape = new Shape();
  // Phones' corners are squarer than a circle's: the curve starts earlier and ends later.
  const k = r * 1.28;
  const c = k * 0.36;
  shape.moveTo(-x + k, -y);
  shape.lineTo(x - k, -y);
  shape.bezierCurveTo(x - c, -y, x, -y + c, x, -y + k);
  shape.lineTo(x, y - k);
  shape.bezierCurveTo(x, y - c, x - c, y, x - k, y);
  shape.lineTo(-x + k, y);
  shape.bezierCurveTo(-x + c, y, -x, y - c, -x, y - k);
  shape.lineTo(-x, -y + k);
  shape.bezierCurveTo(-x, -y + c, -x + c, -y, -x + k, -y);
  return shape;
}

function slab(wide: number, long: number, thick: number, r: number, bevel: number, steps = 6) {
  const geometry = new ExtrudeGeometry(rounded(wide - 2 * bevel, long - 2 * bevel, r - bevel * 0.6), { depth: thick - 2 * bevel, bevelEnabled: true, bevelSize: bevel, bevelThickness: bevel, bevelSegments: steps, curveSegments: 20 });
  geometry.translate(0, 0, -(thick - 2 * bevel) / 2);
  geometry.rotateX(-Math.PI / 2);
  return geometry;
}

/** A flat shape whose picture runs from corner to corner. */
function face(wide: number, long: number, r: number) {
  const geometry = new ShapeGeometry(rounded(wide, long, r), 20);
  const at = geometry.getAttribute("position");
  const uv = new Float32Array(at.count * 2);
  for (let i = 0; i < at.count; i++) uv.set([at.getX(i) / wide + 0.5, at.getY(i) / long + 0.5], i * 2);
  geometry.setAttribute("uv", new BufferAttribute(uv, 2));
  return geometry;
}

function glowTexture() {
  const canvas = document.createElement("canvas");
  canvas.width = canvas.height = 256;
  const paint = canvas.getContext("2d")!;
  const fill = paint.createRadialGradient(128, 128, 0, 128, 128, 128);
  fill.addColorStop(0, "rgba(255,255,255,1)");
  fill.addColorStop(0.09, "rgba(255,255,255,.9)");
  fill.addColorStop(0.16, "rgba(255,255,255,.34)");
  fill.addColorStop(0.38, "rgba(255,255,255,.10)");
  fill.addColorStop(1, "rgba(255,255,255,0)");
  paint.fillStyle = fill;
  paint.fillRect(0, 0, 256, 256);
  return new CanvasTexture(canvas);
}

/** A lens seen from above: rings going down into it, and the coating's colours where a window is reflected. */
function lensTexture() {
  const canvas = document.createElement("canvas");
  canvas.width = canvas.height = 512;
  const paint = canvas.getContext("2d")!;
  const disc = (r: number, fill: string | CanvasGradient, x = 256, y = 256) => { paint.fillStyle = fill; paint.beginPath(); paint.arc(x, y, r, 0, 7); paint.fill(); };
  const round = (r: number, stops: [number, string][], x = 256, y = 256) => {
    const fill = paint.createRadialGradient(x, y, 0, x, y, r);
    for (const [at, color] of stops) fill.addColorStop(at, color);
    return fill;
  };
  disc(256, "#050506");
  // The barrel narrows in steps, each with a thin lit edge.
  for (let i = 0; i < 9; i++) {
    const r = 250 - i * 13;
    disc(r, i % 2 ? "#08090b" : "#0d0f12");
    paint.lineWidth = i % 3 ? 1 : 2.4;
    paint.strokeStyle = `rgba(190,205,235,${i % 3 ? 0.10 : 0.24})`;
    paint.beginPath(); paint.arc(256, 256, r - 1, 2.5, 5.2); paint.stroke();
  }
  // The glass in the middle, with the opening behind it.
  disc(136, round(136, [[0, "#020203"], [0.36, "#030409"], [0.42, "#0a1230"], [0.68, "#142a63"], [0.88, "#22205a"], [1, "#07080f"]]));
  disc(46, "#010102");
  paint.save();
  paint.beginPath(); paint.arc(256, 256, 134, 0, 7); paint.clip();
  paint.globalCompositeOperation = "screen";
  // The window, bent by the glass, and its ghosts on the other side.
  disc(150, round(150, [[0, "rgba(120,170,255,.5)"], [0.4, "rgba(70,110,230,.2)"], [1, "rgba(0,0,0,0)"]], 176, 172), 176, 172);
  disc(70, round(70, [[0, "rgba(190,110,255,.42)"], [1, "rgba(0,0,0,0)"]], 330, 322), 330, 322);
  disc(34, round(34, [[0, "rgba(90,235,190,.55)"], [1, "rgba(0,0,0,0)"]], 306, 296), 306, 296);
  paint.restore();
  paint.fillStyle = "rgba(238,244,255,.92)";
  paint.beginPath(); paint.ellipse(196, 188, 32, 14, -0.78, 0, 7); paint.fill();
  paint.fillStyle = "rgba(238,244,255,.4)";
  paint.beginPath(); paint.ellipse(338, 336, 10, 5, -0.78, 0, 7); paint.fill();
  const texture = new CanvasTexture(canvas);
  texture.colorSpace = SRGBColorSpace;
  texture.anisotropy = 8;
  return texture;
}

/** A flash: a warm lamp behind ribbed glass. */
function flashTexture() {
  const canvas = document.createElement("canvas");
  canvas.width = canvas.height = 128;
  const paint = canvas.getContext("2d")!;
  const fill = paint.createRadialGradient(64, 64, 4, 64, 64, 64);
  for (const [at, color] of [[0, "#fff6d2"], [0.3, "#e6cf8b"], [0.55, "#a79873"], [0.85, "#6c675a"], [1, "#2e2d2a"]] as const) fill.addColorStop(at, color);
  paint.fillStyle = fill;
  paint.fillRect(0, 0, 128, 128);
  for (let r = 10; r < 62; r += 7) {
    paint.lineWidth = 2;
    paint.strokeStyle = r % 2 ? "rgba(30,26,14,.34)" : "rgba(255,250,230,.3)";
    paint.beginPath(); paint.arc(64, 64, r, 0, 7); paint.stroke();
  }
  const texture = new CanvasTexture(canvas);
  texture.colorSpace = SRGBColorSpace;
  return texture;
}

/** The room as metal and glass see it: dark, with a tall window to the left and a strip far above. */
function room(renderer: WebGLRenderer) {
  const scene = new Scene();
  scene.background = new Color(0x020203);
  const lamp = (color: number, power: number, wide: number, high: number, at: [number, number, number]) => {
    const mesh = new Mesh(new PlaneGeometry(wide, high), new MeshBasicMaterial({ color: new Color(color).multiplyScalar(power), side: DoubleSide }));
    mesh.position.set(...at);
    mesh.lookAt(0, 0, 0);
    scene.add(mesh);
  };
  lamp(0xd3dcf2, 7, 3.2, 9, [-8, 6, -5]);
  lamp(0xffffff, 1.5, 7, 3.4, [3.5, 8.5, -7.5]);
  lamp(0xdfe6ff, 2.2, 14, 1.1, [2, 9, -6]);
  lamp(0xffe2c4, 0.7, 5, 3, [9, 4, 6]);
  lamp(0xffffff, 0.1, 20, 20, [0, 12, 0]);
  const generator = new PMREMGenerator(renderer);
  const { texture } = generator.fromScene(scene, 0.035);
  generator.dispose();
  return texture;
}

export class Desk {
  readonly state = restingState();
  readonly renderer: WebGLRenderer;
  readonly camera = new PerspectiveCamera(28, 1, 0.05, 60);
  readonly phone = new Group();
  /** What lifts and leans; `phone` only lies and turns. */
  readonly body = new Group();
  private readonly scene = new Scene();
  private readonly uniforms: Record<string, IUniform>;
  private readonly rim: { value: Color } = { value: new Color(0, 0, 0) };
  private readonly orb: Sprite;
  private readonly core: Sprite;
  private readonly orbLamp = new PointLight(0xffffff, 0, 6, 1.6);
  private readonly screenLamp = new PointLight(0xdfe8ff, 0, 12, 1.4);
  private readonly display: MeshBasicMaterial;
  private readonly glass: MeshBasicMaterial;
  private lens!: MeshBasicMaterial;
  private flash!: MeshBasicMaterial;
  readonly computer = new Group();
  private readonly waves = Array.from({ length: 4 }, () => new Vector4(-99, 0, 0, 0));
  private nextWave = 0;
  private size = new Vector2(1, 1);

  constructor(canvas: HTMLCanvasElement, { ratio = 1.5, antialias = true }: { ratio?: number; antialias?: boolean } = {}) {
    this.renderer = new WebGLRenderer({ canvas, alpha: true, antialias, premultipliedAlpha: true, powerPreference: "high-performance" });
    this.renderer.setPixelRatio(ratio);
    this.renderer.setClearColor(0x000000, 0);
    this.renderer.toneMapping = ACESFilmicToneMapping;
    this.renderer.toneMappingExposure = 1.05;
    this.scene.environment = room(this.renderer);
    this.scene.environmentIntensity = 1.25;

    this.uniforms = {
      uEye: { value: new Vector3() }, uTime: { value: 0 }, uPhone: { value: new Vector4(0, 0, 1, 0) }, uHalf: { value: new Vector2(PHONE.wide / 2, PHONE.long / 2) }, uCorner: { value: PHONE.corner },
      uLift: { value: 0 }, uLean: { value: new Vector2() }, uLeak: { value: new Color(0, 0, 0) }, uWaves: { value: this.waves }, uKey: { value: new Color(0.62, 0.72, 1) },
      uOrb: { value: new Vector3() }, uOrbLight: { value: new Color(0, 0, 0) }, uScreenAt: { value: new Vector3(0, SCREEN.y, SCREEN.z) }, uScreenHalf: { value: new Vector2(SCREEN.wide / 2, SCREEN.high / 2) },
      uScreenLight: { value: new Color(0, 0, 0) }, uFade: { value: 7.5 }, uShadow: { value: 1 },
    };
    const desk = new Mesh(new PlaneGeometry(18, 18).rotateX(-Math.PI / 2), new ShaderMaterial({ vertexShader: DESK_VERT, fragmentShader: DESK_FRAG, uniforms: this.uniforms, transparent: true, depthWrite: false, blending: CustomBlending, blendSrc: OneFactor, blendDst: OneMinusSrcAlphaFactor }));
    desk.renderOrder = -1;
    this.scene.add(desk);

    this.glass = new MeshBasicMaterial({ color: 0x000000, toneMapped: false });
    this.build();
    this.display = new MeshBasicMaterial({ color: 0x000000, toneMapped: false });
    this.buildComputer();

    const glow = glowTexture();
    const sprite = (color: number) => new Sprite(new SpriteMaterial({ map: glow, color, blending: AdditiveBlending, transparent: true, depthWrite: false, toneMapped: false }));
    this.orb = sprite(0x3ddc84);
    this.core = sprite(0xeafff3);
    this.scene.add(this.orb, this.core, this.orbLamp, this.screenLamp);
    this.screenLamp.position.set(0, SCREEN.y, SCREEN.z + 0.5);
  }

  /** The phone. Its camera is a ring and its flash a dot, where Orither's mark has them. */
  private build() {
    // Light from below climbs its edge.
    const catching = <M extends MeshStandardMaterial>(material: M, reach: number, strength: number) => {
      material.onBeforeCompile = (shader) => {
        shader.uniforms.uRim = this.rim;
        shader.vertexShader = shader.vertexShader.replace("#include <common>", "#include <common>\nvarying float vHigh; varying vec3 vOut;").replace("#include <begin_vertex>", "#include <begin_vertex>\nvHigh = position.y; vOut = normal;");
        shader.fragmentShader = shader.fragmentShader
          .replace("#include <common>", "#include <common>\nvarying float vHigh; varying vec3 vOut; uniform vec3 uRim;")
          .replace("#include <emissivemap_fragment>", `#include <emissivemap_fragment>\ntotalEmissiveRadiance += uRim * ${strength.toFixed(2)} * exp(-(vHigh + ${(PHONE.thick / 2).toFixed(4)}) / ${reach.toFixed(4)}) * (0.35 + 0.65 * clamp(1.0 - vOut.y, 0.0, 1.0));`);
      };
      return material;
    };
    const metal = catching(new MeshStandardMaterial({ color: 0x55585e, metalness: 1, roughness: 0.32 }), 0.02, 1.5);
    const back = new MeshPhysicalMaterial({ color: 0x1f2125, metalness: 0.4, roughness: 0.4, clearcoat: 0.6, clearcoatRoughness: 0.3 });
    const frame = new Mesh(slab(PHONE.wide, PHONE.long, PHONE.thick, PHONE.corner, 0.017), metal);
    this.body.add(frame);

    const top = PHONE.thick / 2;
    const backGlass = new Mesh(slab(PHONE.wide - 0.022, PHONE.long - 0.022, 0.012, PHONE.corner - 0.01, 0.005, 3), back);
    backGlass.position.y = top - 0.001;
    this.body.add(backGlass);

    // Its face, which looks at the desk.
    const front = new Mesh(face(PHONE.wide - 0.02, PHONE.long - 0.02, PHONE.corner - 0.01), new MeshPhysicalMaterial({ color: 0x050506, roughness: 0.12, clearcoat: 1, clearcoatRoughness: 0.06 }));
    front.rotation.set(Math.PI / 2, 0, 0);
    front.position.y = -top - 0.0006;
    const picture = new Mesh(face(PHONE.wide - 0.05, PHONE.long - 0.05, PHONE.corner - 0.024), this.glass);
    picture.rotation.set(Math.PI / 2, 0, 0);
    picture.position.y = -top - 0.0016;
    this.body.add(front, picture);

    const lensAt = new Vector3(-0.115, top, -0.52);
    const ring = (radius: number, tube: number, y: number, material: MeshStandardMaterial) => {
      const mesh = new Mesh(new TorusGeometry(radius, tube, 20, 72).rotateX(Math.PI / 2), material);
      mesh.position.set(lensAt.x, lensAt.y + y, lensAt.z);
      this.body.add(mesh);
    };
    const disc = (radius: number, high: number, y: number, material: MeshStandardMaterial, x = lensAt.x, z = lensAt.z) => {
      const mesh = new Mesh(new CylinderGeometry(radius, radius, high, 64), material);
      mesh.position.set(x, lensAt.y + y, z);
      this.body.add(mesh);
      return mesh;
    };
    const dark = new MeshPhysicalMaterial({ color: 0x07080a, metalness: 0.2, roughness: 0.16, clearcoat: 1, clearcoatRoughness: 0.05 });
    const bright = new MeshStandardMaterial({ color: 0x7c8087, metalness: 1, roughness: 0.24 });
    disc(0.142, 0.034, 0.012, metal);
    ring(0.139, 0.0075, 0.030, bright);
    disc(0.128, 0.002, 0.0298, dark);
    const round = (radius: number, y: number, material: MeshBasicMaterial | MeshStandardMaterial, x = lensAt.x, z = lensAt.z) => {
      const mesh = new Mesh(new CircleGeometry(radius, 64).rotateX(-Math.PI / 2), material);
      mesh.position.set(x, lensAt.y + y, z);
      this.body.add(mesh);
    };
    this.lens = new MeshBasicMaterial({ map: lensTexture() });
    round(0.122, 0.0312, this.lens);
    // The flash.
    const [fx, fz] = [lensAt.x + 0.166, lensAt.z - 0.128];
    disc(0.033, 0.006, 0.006, bright, fx, fz);
    this.flash = new MeshBasicMaterial({ map: flashTexture() });
    round(0.029, 0.0095, this.flash, fx, fz);
    const key = (long: number, z: number, x: number) => {
      const mesh = new Mesh(new BoxGeometry(0.012, 0.026, long), metal);
      mesh.position.set(x, 0, z);
      this.body.add(mesh);
    };
    key(0.2, -0.24, PHONE.wide / 2 + 0.0015);
    key(0.12, -0.46, PHONE.wide / 2 + 0.0015);

    this.phone.add(this.body);
    this.scene.add(this.phone);
  }

  private buildComputer() {
    const shell = new MeshStandardMaterial({ color: 0x26282c, metalness: 0.9, roughness: 0.42 });
    const [w, h] = [SCREEN.wide + 0.07, SCREEN.high + 0.07];
    const frame = new Mesh(slab(w, h, 0.07, 0.07, 0.02), shell);
    frame.rotation.x = Math.PI / 2;
    frame.position.set(0, SCREEN.y, SCREEN.z - 0.04);
    const bezel = new Mesh(face(w - 0.012, h - 0.012, 0.06), new MeshStandardMaterial({ color: 0x050506, roughness: 0.3 }));
    bezel.position.set(0, SCREEN.y, SCREEN.z - 0.0035);
    const picture = new Mesh(face(SCREEN.wide, SCREEN.high, 0.03), this.display);
    picture.position.set(0, SCREEN.y, SCREEN.z);
    const neck = new Mesh(new BoxGeometry(0.42, 0.78, 0.05), shell);
    neck.position.set(0, 0.40, SCREEN.z - 0.12);
    const foot = new Mesh(slab(1.15, 0.72, 0.03, 0.09, 0.01), shell);
    foot.position.set(0, 0.018, SCREEN.z - 0.05);
    this.computer.add(frame, bezel, picture, neck, foot);
    this.scene.add(this.computer);
  }

  /** What the computer shows, and the phone. */
  setScreen(texture: Texture | null) { this.dress(this.display, texture); }
  setFace(texture: Texture | null) { this.dress(this.glass, texture); }
  private dress(material: MeshBasicMaterial, texture: Texture | null) {
    if (texture) {
      texture.colorSpace = SRGBColorSpace;
      texture.minFilter = LinearFilter;
      texture.generateMipmaps = false;
      texture.anisotropy = this.renderer.capabilities.getMaxAnisotropy();
    }
    const had = Boolean(material.map);
    material.map = texture;
    if (had !== Boolean(texture)) material.needsUpdate = true;
  }

  /** Sends a wave out from under the phone. */
  ripple(time: number, strength = 1, x = this.state.phone.x, z = this.state.phone.z) {
    this.waves[this.nextWave].set(time, strength, x, z);
    this.nextWave = (this.nextWave + 1) % this.waves.length;
  }

  resize(wide: number, high: number) {
    this.size.set(wide, high);
    this.renderer.setSize(wide, high, false);
    this.camera.aspect = wide / high;
  }

  /** How far the camera has to be from the computer for its screen to be `part` of the view's height. */
  distanceFor(part: number, fov: number) {
    return SCREEN.high / (2 * part * Math.tan((fov * Math.PI) / 360));
  }

  render(time: number) {
    const { phone, light, buzz, orb, screen, camera, key } = this.state;
    // A buzz is quick and small, and never quite the same twice.
    const shake = (speed: number, seed: number) => Math.sin(time * speed + seed) * 0.6 + Math.sin(time * speed * 1.37 + seed * 2.1) * 0.4;
    const x = phone.x + shake(171, 1) * buzz * 0.0065;
    const z = phone.z + shake(188, 4) * buzz * 0.0045;
    const turn = phone.turn + shake(163, 2) * buzz * 0.0075;
    this.phone.position.set(x, PHONE.thick / 2 + 0.004 + phone.lift + Math.abs(shake(203, 7)) * buzz * 0.0035, z);
    this.phone.rotation.set(0, turn, 0);
    this.body.rotation.set(phone.pitch, 0, phone.roll + phone.flip * Math.PI);

    const u = this.uniforms;
    u.uTime.value = time;
    u.uPhone.value.set(x, z, Math.cos(turn), Math.sin(turn));
    u.uLift.value = phone.lift;
    u.uLean.value.set(Math.sin(phone.roll) * 2, -Math.sin(phone.pitch) * 2);
    const under = light.power * (1 - Math.min(1, phone.flip * 2)) * (1 + buzz * 0.10 * shake(60, 3));
    u.uLeak.value.setRGB(light.r * under, light.g * under, light.b * under);
    this.rim.value.setRGB(light.r * under, light.g * under, light.b * under).multiplyScalar(Math.max(0.12, 1 - phone.lift * 3));
    u.uKey.value.setRGB(0.62 * key, 0.72 * key, 1 * key);
    this.scene.environmentIntensity = 1.25 * key;
    this.lens.color.setScalar(0.85 * key);
    this.flash.color.setScalar(0.5 * key);

    u.uOrb.value.set(orb.x, orb.y, orb.z);
    u.uOrbLight.value.setRGB(0.24, 0.86, 0.52).multiplyScalar(orb.power * 1.6);
    for (const [sprite, size] of [[this.orb, 0.95], [this.core, 0.2]] as const) {
      sprite.position.set(orb.x, orb.y, orb.z);
      sprite.scale.setScalar(size * orb.size);
      sprite.material.opacity = Math.min(1, orb.power);
      sprite.visible = orb.power > 0.002;
    }
    this.orbLamp.position.set(orb.x, orb.y + 0.03, orb.z);
    this.orbLamp.color.setRGB(0.3, 1, 0.6);
    this.orbLamp.intensity = orb.power * 0.9;

    this.display.color.setScalar(this.display.map ? screen.picture : 0);
    this.glass.color.setScalar(this.glass.map ? phone.glow : 0);
    u.uScreenLight.value.setRGB(0.72, 0.84, 0.92).multiplyScalar(screen.power);
    this.screenLamp.intensity = screen.power * 1.5;

    this.camera.position.set(camera.x, camera.y, camera.z);
    this.camera.fov = camera.fov;
    this.camera.lookAt(camera.atX, camera.atY, camera.atZ);
    u.uEye.value.copy(this.camera.position);
    if (camera.shiftX || camera.shiftY) this.camera.setViewOffset(this.size.x, this.size.y, -camera.shiftX * this.size.x, -camera.shiftY * this.size.y, this.size.x, this.size.y);
    else this.camera.clearViewOffset();
    this.camera.updateProjectionMatrix();
    this.renderer.render(this.scene, this.camera);
  }

  dispose() {
    this.renderer.dispose();
  }
}


