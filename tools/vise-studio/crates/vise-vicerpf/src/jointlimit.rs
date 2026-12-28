//! Ball-joint limit records read from fragment resources. Layout from vicerpf `src/jointlimit.rs` (MIT).

use anyhow::{ensure, Context, Result};

#[derive(Debug, PartialEq)]
pub struct Limit {
    pub bone: u32,
    frame: [f32; 4],
    twist: [f32; 2],
    points: Vec<[f32; 3]>,
    mode: u8,
    axis: char,
}

fn u32_at(d: &[u8], o: usize) -> Result<u32> {
    Ok(u32::from_le_bytes(d.get(o..o + 4).context("read past the end")?.try_into()?))
}

fn f32_at(d: &[u8], o: usize) -> Result<f32> {
    Ok(f32::from_le_bytes(d.get(o..o + 4).context("read past the end")?.try_into()?))
}

pub fn limit(d: &[u8], o: usize) -> Result<Limit> {
    let d = d.get(o..o + 0x90).context("it runs past the end")?;
    let f = |o: usize| {
        let x = f32_at(d, o)?;
        ensure!(x.is_finite(), "no number at +{o:X}");
        Ok(x)
    };
    let points = u32_at(d, 0x78)? as usize;
    ensure!(points <= 8, "{points} points, it holds 8");
    Ok(Limit {
        bone: u32_at(d, 0x80)?,
        frame: [f(0)?, f(4)?, f(8)?, f(12)?],
        twist: [f(0x10)?, f(0x14)?],
        points: (0..points)
            .map(|i| Ok([f(0x18 + 12 * i)?, f(0x1C + 12 * i)?, f(0x20 + 12 * i)?]))
            .collect::<Result<_>>()?,
        mode: d[0x7C],
        axis: *['x', 'y', 'z']
            .get(d[0x7D] as usize)
            .with_context(|| format!("it twists about axis {}", d[0x7D]))?,
    })
}

impl Limit {
    pub fn json(&self) -> String {
        let list = |l: &[f32]| format!("[{}]", l.iter().map(f32::to_string).collect::<Vec<_>>().join(", "));
        let frame = if self.frame == [0.0, 0.0, 0.0, 1.0] {
            String::new()
        } else {
            format!("\"frame\": {}, ", list(&self.frame))
        };
        let points: Vec<String> = self.points.iter().map(|p| list(p)).collect();
        format!(
            "{frame}\"axis\": \"{}\", \"twist\": {}, \"mode\": {}, \"points\": [{}]",
            self.axis,
            list(&self.twist),
            self.mode,
            points.join(", ")
        )
    }
}
