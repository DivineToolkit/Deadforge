//! Particle edits on small hand-made files, checked as the engine reads them.

use dl_vfx::heat::{heat_vpcf, Stop};
use s2_kv3::{Compression, Document, Flag, Header, Node, Val, Version, WireType};
use s2_particle::typed::{Color, ColorValue, FloatSource, GradientStop, Value, VecInput};
use s2_particle::{Format, List, ParticleFile};
use s2_resource::{FourCC, ResourceBuf};

fn s(v: &str) -> Node {
    Node::new(WireType::String, Val::String(v.into()))
}

fn int(v: i64) -> Node {
    Node::new(WireType::Int32, Val::Int(v))
}

fn list(items: Vec<Node>) -> Node {
    Node::new(WireType::Array, Val::Array(items))
}

fn ints(v: &[i64]) -> Node {
    list(v.iter().map(|i| int(*i)).collect())
}

fn dbls(v: &[f64]) -> Node {
    list(v.iter().map(|d| Node::new(WireType::Double, Val::Double(*d))).collect())
}

fn obj(members: Vec<(&str, Node)>) -> Node {
    Node::new(WireType::Object, Val::Object(members.into_iter().map(|(k, n)| (k.to_owned(), n)).collect()))
}

fn class(name: &str, mut members: Vec<(&str, Node)>) -> Node {
    members.insert(0, ("_class", s(name)));
    obj(members)
}

// A compiled particle file of format `vpcf<n>` whose definition holds `members`.
fn file(n: u8, members: Vec<(&str, Node)>) -> Vec<u8> {
    let Some(format) = Format::Vpcf(n).guid() else { panic!("no vpcf{n}") };
    let header = Header { version: Version::V5, format, compression: Compression::Lz4 { frame_size: 16384 }, dict_id: 0 };
    let data = Document::new(header, class("CParticleSystemDefinition", members)).encode().unwrap_or_else(|e| panic!("{e}"));
    let mut buf = ResourceBuf::new(1);
    buf.push(FourCC::DATA, data).unwrap_or_else(|e| panic!("{e}"));
    buf.encode()
}

// Black in a colour field (left alone), a random colour, a tint written from a bare vector, and a literal colour the engine never reads.
fn colourful(n: u8) -> Vec<u8> {
    file(
        n,
        vec![
            ("m_nBehaviorVersion", int(12)),
            ("m_ConstantColor", ints(&[0, 0, 0])),
            ("m_Initializers", list(vec![class("C_INIT_RandomColor", vec![("m_ColorMin", ints(&[255, 0, 0])), ("m_ColorMax", ints(&[200, 20, 20]))])])),
            (
                "m_Operators",
                list(vec![
                    class("C_OP_SetVec", vec![("m_InputValue", dbls(&[0.3, 0.5, 0.25]))]),
                    class(
                        "C_OP_SetVec",
                        vec![
                            (
                                "m_InputValue",
                                obj(vec![
                                    ("m_nType", s("PVEC_TYPE_LITERAL")),
                                    ("m_vLiteralValue", dbls(&[1.0, 1.0, 1.0])),
                                    ("m_LiteralColor", ints(&[9, 9, 9])),
                                ]),
                            ),
                            ("m_nOutputField", int(3)),
                        ],
                    ),
                ]),
            ),
        ],
    )
}

#[test]
fn colours_are_found_by_their_schema_type() {
    let slots = dl_vfx::scan_vpcf(&colourful(61)).unwrap();
    let paths: Vec<&str> = slots.iter().map(|s| s.path.as_str()).collect();
    assert_eq!(paths, ["/m_Initializers/0/m_ColorMin", "/m_Initializers/0/m_ColorMax", "/m_Operators/0/m_InputValue"]);
    assert_eq!((slots[2].rgb, slots[2].scale), ([77, 128, 64], dl_vfx::Scale::Unit));
}

#[test]
fn a_recolor_is_written_converted_to_the_current_format() {
    let p = dl_vfx::recolor_vpcf(&colourful(61), |c| [c[0], 255, c[2]]).unwrap();
    assert_eq!((p.changed, p.skipped), (3, 0));
    let f = ParticleFile::read(&p.bytes).unwrap();
    assert_eq!(f.format(), Format::CURRENT);
    let got: Vec<ColorValue> = f.system().colors().unwrap().into_iter().map(|c| c.value).collect();
    let want = [
        ColorValue::Bytes(Color::rgb(0, 0, 0)),
        ColorValue::Bytes(Color::rgb(255, 255, 0)),
        ColorValue::Bytes(Color::rgb(200, 255, 20)),
        ColorValue::Unit([0.3, 1.0, 0.25]),
    ];
    assert_eq!(got, want);
}

fn res(v: &str) -> Node {
    Node { ty: WireType::String, flag: Some(Flag::Resource), value: Val::String(v.into()) }
}

// Initial particles, an emitter whose rate comes from a control point, one with a bare count, and a child system.
fn busy(n: u8) -> Vec<u8> {
    let rate = obj(vec![("m_nType", s("PF_TYPE_CONTROL_POINT_COMPONENT")), ("m_nControlPoint", int(1)), ("m_nVectorComponent", int(0))]);
    file(
        n,
        vec![
            ("m_nBehaviorVersion", int(12)),
            ("m_nInitialParticles", int(5)),
            (
                "m_Emitters",
                list(vec![
                    class("C_OP_ContinuousEmitter", vec![("m_flEmitRate", rate)]),
                    class("C_OP_InstantaneousEmitter", vec![("m_nParticlesToEmit", int(10))]),
                ]),
            ),
            ("m_Renderers", list(vec![class("C_OP_RenderSprites", vec![])])),
            ("m_Children", list(vec![obj(vec![("m_ChildRef", res("particles/x/child.vpcf"))])])),
        ],
    )
}

#[test]
fn a_hidden_effect_makes_no_particle_and_no_child() {
    let p = dl_vfx::hide_vpcf(&busy(61)).unwrap();
    assert_eq!((p.changed, p.skipped), (4, 0));
    let f = ParticleFile::read(&p.bytes).unwrap();
    assert_eq!(f.format(), Format::CURRENT);
    let s = f.system();
    assert_eq!((s.functions(List::Emitters).len(), s.children().len(), s.functions(List::Renderers).len()), (0, 0, 1));
    assert_eq!(s.typed().unwrap().effective("m_nInitialParticles").unwrap().value(), Some(&Value::Int(0)));
}

#[test]
fn an_effect_that_makes_nothing_is_left_as_it_is() {
    let f = file(66, vec![("m_Renderers", list(vec![class("C_OP_RenderSprites", vec![])]))]);
    let p = dl_vfx::hide_vpcf(&f).unwrap();
    assert_eq!((p.changed, p.bytes), (0, f));
}

fn dbl(v: f64) -> Node {
    Node::new(WireType::Double, Val::Double(v))
}

fn with_operators(n: u8, operators: Vec<Node>) -> Vec<u8> {
    file(n, vec![("m_nBehaviorVersion", int(12)), ("m_Emitters", list(vec![class("C_OP_InstantaneousEmitter", vec![])])), ("m_Operators", list(operators))])
}

fn stops() -> [Stop; 2] {
    [Stop { pos: 1.0, rgb: [128, 0, 0] }, Stop { pos: 0.0, rgb: [255, 255, 255] }]
}

// The gradient and range the last operator writes the tint from, when it reads the particle's age.
fn age_gradient(bytes: &[u8]) -> (usize, [f64; 2], Vec<GradientStop>) {
    let f = ParticleFile::read(bytes).unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(f.format(), Format::CURRENT);
    let ops = f.system().functions(List::Operators);
    let Some(op) = ops.last().and_then(|e| e.function()) else { panic!("no operator") };
    let o = op.typed().unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(o.class().name, "C_OP_SetVec");
    let Ok(Some(Value::VecInput(VecInput::Gradient { input, range, gradient }))) = o.get("m_InputValue") else { panic!("no gradient") };
    assert_eq!(input.source, FloatSource::ParticleAgeNormalized);
    (ops.len(), range, gradient.stops)
}

#[test]
fn heat_adds_the_colour_over_life_operator() {
    let (bytes, added) = heat_vpcf(&with_operators(61, vec![class("C_OP_Decay", vec![])]), &stops()).unwrap();
    assert!(added);
    let want = vec![GradientStop { position: 0.0, color: Color::rgb(255, 255, 255) }, GradientStop { position: 1.0, color: Color::rgb(128, 0, 0) }];
    assert_eq!(age_gradient(&bytes), (2, [0.0, 1.0], want));
}

#[test]
fn heat_replaces_the_stops_of_an_existing_operator() {
    let input = obj(vec![
        ("m_nType", s("PVEC_TYPE_FLOAT_INTERP_GRADIENT")),
        ("m_FloatInterp", obj(vec![("m_nType", s("PF_TYPE_PARTICLE_AGE_NORMALIZED"))])),
        ("m_flInterpInput1", dbl(0.5)),
        ("m_Gradient", obj(vec![("m_Stops", list(vec![]))])),
    ]);
    let (bytes, added) = heat_vpcf(&with_operators(66, vec![class("C_OP_SetVec", vec![("m_InputValue", input)])]), &stops()).unwrap();
    assert!(!added);
    let (n, range, got) = age_gradient(&bytes);
    assert_eq!((n, range, got.len()), (1, [0.0, 0.5], 2));
}

#[test]
fn heat_needs_an_operator_list() {
    let err = heat_vpcf(&file(66, vec![("m_nBehaviorVersion", int(12))]), &stops()).unwrap_err();
    assert_eq!(err, "this part of the effect has no operators to add colors to");
}

#[test]
fn a_file_the_game_refuses_whole_is_not_edited() {
    let f = file(66, vec![("m_nBehaviorVersion", int(12)), ("m_Operators", list(vec![class("CParticleFunctionOperator", vec![])]))]);
    let err = dl_vfx::scan_vpcf(&f).unwrap_err();
    assert!(err.starts_with("the game refuses this file: error: m_Operators[0]: "), "{err}");
    assert!(dl_vfx::hide_vpcf(&f).unwrap_err().starts_with("the game refuses this file: "));
}

#[test]
fn a_class_the_app_does_not_know_is_named_and_nothing_is_written() {
    let f = file(66, vec![("m_nBehaviorVersion", int(12)), ("m_Operators", list(vec![class("C_OP_NotAClass", vec![])]))]);
    let want =
        "m_Operators[0]: C_OP_NotAClass is a particle class this version of the app does not know (the game may be newer than the app); the file is not edited";
    assert_eq!(dl_vfx::scan_vpcf(&f).unwrap_err(), want);
    assert_eq!(dl_vfx::hide_vpcf(&f).unwrap_err(), want);
    assert_eq!(dl_vfx::recolor_vpcf(&f, |c| c).unwrap_err(), want);
}

#[test]
fn hide_overwrites_initial_particles_it_cannot_read() {
    let f =
        file(66, vec![("m_nBehaviorVersion", int(12)), ("m_nInitialParticles", s("five")), ("m_Renderers", list(vec![class("C_OP_RenderSprites", vec![])]))]);
    let p = dl_vfx::hide_vpcf(&f).unwrap();
    assert_eq!(p.changed, 1);
    let f = ParticleFile::read(&p.bytes).unwrap();
    assert_eq!(f.system().typed().unwrap().effective("m_nInitialParticles").unwrap().value(), Some(&Value::Int(0)));
}

fn local_speed(json: &str) -> serde_json::Value {
    let v: serde_json::Value = serde_json::from_str(json).unwrap_or_else(|e| panic!("{e}"));
    v["m_Initializers"][0]["m_LocalCoordinateSystemSpeedMin"].clone()
}

#[test]
fn the_preview_shows_an_older_file_as_converted_before_and_after_an_edit() {
    let speed = obj(vec![("m_nType", s("PVEC_TYPE_LITERAL")), ("m_vLiteralValue", dbls(&[0.0, 50.0, 0.0]))]);
    let f = file(
        61,
        vec![
            ("m_nBehaviorVersion", int(12)),
            ("m_ConstantColor", ints(&[255, 0, 0])),
            ("m_Initializers", list(vec![class("C_INIT_CreateWithinSphereTransform", vec![("m_LocalCoordinateSystemSpeedMin", speed)])])),
        ],
    );
    let edited = dl_vfx::recolor_vpcf(&f, |c| [c[1], c[0], c[2]]).unwrap().bytes;
    let (before, after) = (local_speed(&dl_vfx::preview_json(&f).unwrap()), local_speed(&dl_vfx::preview_json(&edited).unwrap()));
    assert_eq!(before, after);
    assert_eq!(after["m_vLiteralValue"][1], -50.0);
}

#[test]
fn an_edit_of_a_file_with_many_problems_stays_linear() {
    let op = || class("C_OP_Decay", vec![("m_bDisableOperator", s("maybe")), ("m_flOpStrength", s("x"))]);
    let f =
        file(66, vec![("m_nBehaviorVersion", int(12)), ("m_ConstantColor", ints(&[255, 0, 0])), ("m_Operators", list((0..128_000).map(|_| op()).collect()))]);
    let problems = s2_particle::validate::validate(&ParticleFile::read(&f).unwrap(), None).errors().count();
    assert!(problems >= 128_000, "{problems}");
    // Linear takes a few seconds; comparing every pair takes many minutes.
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || tx.send(dl_vfx::recolor_vpcf(&f, |c| [c[1], c[0], c[2]]).map(|p| p.changed)));
    let got = rx.recv_timeout(std::time::Duration::from_secs(60)).unwrap_or_else(|e| panic!("no edit within 60 s: {e}"));
    assert_eq!(got, Ok(1));
}

// As before the crate: stored numbers all whole and none above 1 are not a colour; black with alpha 255 is.
#[test]
fn black_with_no_channel_above_one_is_not_a_colour() {
    let f = file(
        66,
        vec![
            ("m_nBehaviorVersion", int(12)),
            ("m_ConstantColor", ints(&[0, 0, 0])),
            ("m_Initializers", list(vec![class("C_INIT_RandomColor", vec![("m_ColorMin", ints(&[0, 0, 0, 0])), ("m_ColorMax", ints(&[0, 0, 0, 255]))])])),
            (
                "m_Operators",
                list(vec![
                    class("C_OP_SetVec", vec![("m_InputValue", dbls(&[0.0, 0.0, 0.0]))]),
                    class("C_OP_SetVec", vec![("m_InputValue", dbls(&[1.0, 0.0, 0.5]))]),
                ]),
            ),
        ],
    );
    let paths: Vec<String> = dl_vfx::scan_vpcf(&f).unwrap().into_iter().map(|s| s.path).collect();
    assert_eq!(paths, ["/m_Initializers/0/m_ColorMax", "/m_Operators/1/m_InputValue"]);
    let p = dl_vfx::recolor_vpcf(&f, |_| [255, 120, 0]).unwrap();
    assert_eq!(p.changed, 2);
    let got: Vec<ColorValue> = ParticleFile::read(&p.bytes).unwrap().system().colors().unwrap().into_iter().map(|c| c.value).collect();
    let orange = ColorValue::Bytes(Color { rgb: [255, 120, 0], alpha: Some(255) });
    let black = |alpha| ColorValue::Bytes(Color { rgb: [0, 0, 0], alpha });
    assert_eq!(got, [black(None), black(Some(0)), orange, ColorValue::Unit([0.0; 3]), ColorValue::Unit([1.0, 120.0 / 255.0, 0.0])]);
}

// White in whole numbers up to 1 is a scale in the game's files, never a colour.
#[test]
fn whole_ones_are_not_a_colour() {
    let f = file(
        66,
        vec![
            ("m_nBehaviorVersion", int(12)),
            ("m_ConstantColor", ints(&[1, 1, 1])),
            ("m_Initializers", list(vec![class("C_INIT_RandomColor", vec![("m_ColorMin", ints(&[1, 0, 0, 1])), ("m_ColorMax", ints(&[2, 0, 0]))])])),
            (
                "m_Operators",
                list(vec![
                    class("C_OP_SetVec", vec![("m_InputValue", dbls(&[1.0, 1.0, 1.0]))]),
                    class("C_OP_SetVec", vec![("m_InputValue", dbls(&[1.0, 0.0, 0.0]))]),
                    class("C_OP_SetVec", vec![("m_InputValue", dbls(&[0.5, 0.0, 1.5]))]),
                ]),
            ),
        ],
    );
    let paths: Vec<String> = dl_vfx::scan_vpcf(&f).unwrap().into_iter().map(|s| s.path).collect();
    assert_eq!(paths, ["/m_Initializers/0/m_ColorMax"]);
}

// Read back without the crate that wrote it, by the names the game's own files use.
#[test]
fn the_written_heat_operator_is_what_the_game_stores() {
    let (bytes, _) = heat_vpcf(&with_operators(66, vec![class("C_OP_Decay", vec![])]), &stops()).unwrap();
    let data = s2_resource::Resource::parse(&bytes).unwrap().data().unwrap().to_vec();
    let root = s2_kv3::decode(&data).unwrap().to_value();
    let Some(s2_kv3::Value::Array(ops)) = root.get("m_Operators") else { panic!("no operators") };
    let json = |v: &s2_kv3::Value| dl_vfx::to_json(v);
    assert_eq!(ops.len(), 2);
    assert_eq!(
        json(&ops[1]),
        serde_json::json!({
            "_class": "C_OP_SetVec",
            "m_InputValue": {
                "m_nType": "PVEC_TYPE_FLOAT_INTERP_GRADIENT",
                "m_FloatInterp": { "m_nType": "PF_TYPE_PARTICLE_AGE_NORMALIZED" },
                "m_Gradient": { "m_Stops": [
                    { "m_flPosition": 0.0, "m_Color": [255.0, 255.0, 255.0] },
                    { "m_flPosition": 1.0, "m_Color": [128.0, 0.0, 0.0] },
                ] },
            },
        })
    );
}
