// Runs the page's own shader text on numbers, for tests: scalars are numbers, vectors arrays, a texture a function.
const TYPES = /^(void|float|int|uint|bool|vec[234]|ivec2|mat4|sampler2D|Cell)$/;
const BINARY = [["||"], ["&&"], ["==", "!="], ["<", ">", "<=", ">="], ["+", "-"], ["*", "/", "%"]];

const each = (f, ...v) => {
  const n = v.find(Array.isArray)?.length;
  return n ? Array.from({ length: n }, (_, i) => f(...v.map((x) => (Array.isArray(x) ? x[i] : x)))) : f(...v);
};
const dot = (a, b) => (Array.isArray(a) ? a.reduce((s, x, i) => s + x * b[i], 0) : a * b);
const clamp = (x, a, b) => Math.min(Math.max(x, a), b);
const vec = (n) => (...v) => {
  const all = v.flat();
  return all.length === 1 ? Array(n).fill(all[0]) : all.slice(0, n);
};
const BUILT_IN = {
  float: Number, int: Math.trunc, vec2: vec(2), vec3: vec(3), vec4: vec(4), ivec2: vec(2), Cell: (crop, first, second, mixed, between) => ({ crop, first, second, mixed, between }),
  mix: (a, b, t) => each((a, b, t) => a + (b - a) * t, a, b, t),
  pow: (a, b) => each(Math.pow, a, b),
  step: (e, x) => each((e, x) => (x < e ? 0 : 1), e, x),
  smoothstep: (a, b, x) => { const t = clamp((x - a) / (b - a), 0, 1); return t * t * (3 - 2 * t); },
  fract: (x) => each((x) => x - Math.floor(x), x), floor: (x) => each(Math.floor, x), roundEven: (x) => each((x) => (Math.abs(x % 1) === 0.5 ? 2 * Math.round(x / 2) : Math.round(x)), x), abs: (x) => each(Math.abs, x),
  mod: (a, b) => a - b * Math.floor(a / b), max: (a, b) => each(Math.max, a, b), min: (a, b) => each(Math.min, a, b),
  clamp: (x, a, b) => each(clamp, x, a, b), sin: Math.sin, cos: Math.cos, radians: (x) => (x * Math.PI) / 180,
  dot, length: (a) => Math.hypot(...a), normalize: (a) => a.map((x) => x / Math.hypot(...a)),
  cross: (a, b) => [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]],
  texture: (map, uv) => map(uv), textureGrad: (map, uv) => map(uv), dFdx: (v) => v.map(() => 0), dFdy: (v) => v.map(() => 0),
  floatBitsToUint: (x) => new Uint32Array(Float32Array.of(x).buffer)[0], uintBitsToFloat: (x) => new Float32Array(Uint32Array.of(x).buffer)[0],
  textureSize: (map) => map.size, texelFetch: (map, at) => map(at),
};
const OPS = {
  "+": (a, b) => a + b, "-": (a, b) => a - b, "*": (a, b) => a * b, "/": (a, b) => a / b, "%": (a, b) => a % b,
  "<": (a, b) => a < b, ">": (a, b) => a > b, "<=": (a, b) => a <= b, ">=": (a, b) => a >= b,
};
const same = (a, b) => (Array.isArray(a) ? a.every((x, i) => x === b[i]) : a === b);

function parse(source) {
  const t = source.replace(/\/\/.*/g, "").match(/[A-Za-z_]\w*|\d+\.?\d*(?:e-?\d+)?u?|\|\||&&|[=!<>*+/-]=|[^\s\w]/g);
  let at = 0;
  const next = () => t[at++];
  const skip = (s) => t[at] === s && ++at > 0;
  const need = (s) => { if (next() !== s) throw new Error(`"${s}" is missing before: ${t.slice(at - 1, at + 9).join(" ")}`); };
  const list = (one, end) => { const all = []; while (!skip(end)) { all.push(one()); skip(","); } return all; };

  const atom = () => {
    if (skip("(")) { const e = expression(); need(")"); return post(e); }
    if (skip("-")) { const e = atom(); return (s) => each((x) => -x, e(s)); }
    if (skip("!")) { const e = atom(); return (s) => !e(s); }
    const w = next();
    if (/^\d/.test(w)) return () => parseFloat(w);
    if (w === "true" || w === "false") return () => w === "true";
    if (skip("(")) {
      const args = list(expression, ")");
      return post((s) => {
        const f = s.functions[w] ?? BUILT_IN[w];
        if (!f) throw new Error(`the shader calls ${w}`);
        return f(...args.map((a) => a(s)));
      });
    }
    return post((s) => {
      if (!(w in s.vars)) throw new Error(`the shader reads ${w}`);
      return s.vars[w];
    });
  };
  const post = (e) => {
    if (!skip(".")) return e;
    const name = next();
    return post((s) => {
      const v = e(s);
      if (!Array.isArray(v)) return v[name];
      const got = [...name].map((c) => v["xyzwrgba".indexOf(c) % 4]);
      return got.length > 1 ? got : got[0];
    });
  };
  const binary = (level) => {
    if (level === BINARY.length) return atom();
    let a = binary(level + 1);
    while (BINARY[level].includes(t[at])) {
      const [op, l, r] = [next(), a, binary(level + 1)];
      if (op === "||") a = (s) => l(s) || r(s);
      else if (op === "&&") a = (s) => l(s) && r(s);
      else if (op === "==") a = (s) => same(l(s), r(s));
      else if (op === "!=") a = (s) => !same(l(s), r(s));
      // A matrix is its rows.
      else a = (s) => { const [x, y] = [l(s), r(s)]; return op === "*" && Array.isArray(x[0]) ? x.map((row) => dot(row, y)) : each(OPS[op], x, y); };
    }
    return a;
  };
  const expression = () => {
    const c = binary(0);
    if (!skip("?")) return c;
    const a = expression();
    need(":");
    const b = expression();
    return (s) => (c(s) ? a(s) : b(s));
  };

  const RETURN = Symbol("return");
  const statement = () => {
    if (skip("{")) { const all = list(statement, "}"); return (s) => { for (const x of all) { const r = x(s); if (r) return r; } }; }
    if (skip("if")) {
      need("(");
      const c = expression();
      need(")");
      const a = statement();
      const b = skip("else") ? statement() : () => undefined;
      return (s) => (c(s) ? a(s) : b(s));
    }
    if (skip("return")) { const e = expression(); need(";"); return (s) => ({ [RETURN]: e(s) }); }
    if (skip("discard")) { need(";"); return () => ({ discarded: true }); }
    if (skip(";")) return () => undefined;
    if (TYPES.test(t[at]) && t[at + 1] !== "(") { next(); return declared(); }
    const name = next();
    const part = skip(".") ? next() : null;
    const op = next();
    const e = expression();
    need(";");
    return (s) => {
      const old = part ? post2(s.vars[name], part) : s.vars[name];
      const v = op === "=" ? e(s) : each(OPS[op[0]], old, e(s));
      if (part) { s.vars[name] = [...s.vars[name]]; [...part].forEach((c, i) => (s.vars[name]["xyzwrgba".indexOf(c) % 4] = Array.isArray(v) ? v[i] : v)); }
      else s.vars[name] = v;
    };
  };
  const post2 = (v, part) => (part.length > 1 ? [...part].map((c) => v["xyzwrgba".indexOf(c) % 4]) : v["xyzwrgba".indexOf(part) % 4]);
  const declared = () => {
    const all = [];
    do { const name = next(); all.push([name, skip("=") ? expression() : null]); } while (skip(","));
    need(";");
    return (s) => { for (const [name, e] of all) s.vars[name] = e?.(s); };
  };

  const functions = {};
  const globals = [];
  while (at < t.length) {
    if (["precision", "in", "out", "uniform", "struct"].includes(t[at])) {
      const struct = next() === "struct";
      while (next() !== (struct ? "}" : ";"));
      if (struct) need(";");
      continue;
    }
    skip("const");
    next();
    if (t[at + 1] !== "(") { globals.push(declared()); continue; }
    const name = next();
    need("(");
    const params = list(() => { next(); return next(); }, ")");
    const body = statement();
    functions[name] = (s) => (...args) => {
      const inner = { ...s, vars: Object.create(s.vars) };
      params.forEach((p, i) => (inner.vars[p] = args[i]));
      const r = body(inner);
      return name === "main" ? { ...inner.vars, ...r } : r?.[RETURN];
    };
  }
  return { functions, globals };
}

/** What `main` leaves in its variables, given the inputs and uniforms. */
export function run(source, inputs) {
  const { functions, globals } = parse(source);
  const s = { vars: { ...inputs }, functions: {} };
  for (const [k, f] of Object.entries(functions)) s.functions[k] = (...a) => f(s)(...a);
  globals.forEach((g) => g(s));
  return s.functions.main();
}
