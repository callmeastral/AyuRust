//! Helpers for the original, procedurally animated demo assets.
use serde_json::{Value as V, json};
pub fn solid(rgb: u32) -> V {
    let mut c = [0.; 4];
    for (i, b) in c.iter_mut().take(3).enumerate() {
        *b = ((rgb >> (16 - i * 8)) & 255) as f32 / 255.;
    }
    c[3] = 1.;
    json!({"ty":"fl","o":{"a":0,"k":100},"c":{"a":0,"k":c},"r":1})
}
pub fn base() -> V {
    json!({"o":{"a":0,"k":100},"s":{"a":0,"k":[100,100]},"r":{"a":0,"k":0},"a":{"a":0,"k":[0,0]},"p":{"a":0,"k":[0,0]}})
}
pub fn keys(frames: &[(u32, V)]) -> V {
    let values = frames
        .iter()
        .enumerate()
        .map(|(i, (time, v))| {
            if let Some((_, n)) = frames.get(i + 1) {
                json!({"t":time,"s":v,"e":n,"i":{"x":[0.64],"y":[1.0]},"o":{"x":[0.36],"y":[0.0]}})
            } else {
                json!({"t":time,"s":v})
            }
        })
        .collect::<Vec<_>>();
    json!({"a":1,"k":values})
}

pub fn group(mut elements: Vec<V>, mut transform: V) -> V {
    transform["ty"] = json!("tr");
    elements.push(transform);
    json!({"ty":"gr","it":elements})
}
pub fn oval(at: [i32; 2], size: [i32; 2], color: u32) -> V {
    group(
        vec![
            json!({"ty":"el","d":1,"p":{"a":0,"k":at},"s":{"a":0,"k":size}}),
            solid(color),
        ],
        base(),
    )
}
pub fn shape(points: &[[i32; 2]], in_t: &[[i32; 2]], out_t: &[[i32; 2]], color: u32) -> V {
    group(
        vec![
            json!({"ty":"sh","ks":{"a":0,"k":{"c":true,"v":points,"i":in_t,"o":out_t}}}),
            solid(color),
        ],
        base(),
    )
}
