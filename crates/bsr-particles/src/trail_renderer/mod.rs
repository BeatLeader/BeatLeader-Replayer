//! Unity's TrailRenderer point history: a point per moved frame past minVertexDistance, kept for
//! `time` seconds after the next one, the tail sliding toward its successor as it expires.

use std::collections::VecDeque;

use glam::Vec3;
use serde_json::Value;

use crate::line::LineParams;

#[derive(Clone, Debug, Default)]
pub struct TrailParams {
    pub time: f32,
    pub min_vertex_distance: f32,
    pub emitting: bool,
    pub apply_active_color_space: bool,
    pub line: LineParams,
}

impl TrailParams {
    /// The exporter's form of a TrailRenderer.
    pub fn parse(v: &Value) -> TrailParams {
        let flag = |k: &str, d: bool| {
            v[k].as_i64()
                .map_or_else(|| v[k].as_bool().unwrap_or(d), |x| x != 0)
        };
        TrailParams {
            time: v["m_Time"].as_f64().unwrap_or(5.0) as f32,
            min_vertex_distance: v["m_MinVertexDistance"].as_f64().unwrap_or(0.1) as f32,
            emitting: flag("m_Emitting", true),
            apply_active_color_space: flag("m_ApplyActiveColorSpace", true),
            line: LineParams::parse(&v["m_Parameters"]),
        }
    }
}

#[derive(Clone, Copy, Debug)]
struct Point {
    pos: Vec3,
    time: f32,
    emitting: bool,
}

#[derive(Clone, Debug, Default)]
pub struct TrailState {
    /// Oldest first.
    points: VecDeque<Point>,
    distance: f32,
    last: Option<Vec3>,
}

impl TrailState {
    pub fn clear(&mut self) {
        *self = TrailState::default();
    }

    pub fn is_empty(&self) -> bool {
        self.points.is_empty()
    }

    pub fn len(&self) -> usize {
        self.points.len()
    }

    /// The transform as the renderer is created: no point.
    pub fn place(&mut self, pos: Vec3) {
        self.last = Some(pos);
    }

    fn add(&mut self, time: f32, pos: Vec3, emitting: bool) {
        if let Some(newest) = self.points.back() {
            self.distance += (newest.pos - pos).length();
        }
        self.points.push_back(Point {
            pos,
            time,
            emitting,
        });
    }

    /// A frame whose transform changed.
    pub fn moved(&mut self, params: &TrailParams, time: f32, pos: Vec3, emitting: bool) {
        if self.points.is_empty() {
            if let Some(prev) = self.last {
                self.add(time, prev, emitting);
            }
        }
        match self.points.back() {
            None => self.add(time, pos, emitting),
            Some(newest) => {
                let mvd = params.min_vertex_distance;
                if mvd * mvd < (newest.pos - pos).length_squared() {
                    self.add(time, pos, emitting);
                }
            }
        }
        self.remove_old(time, params.time);
        self.last = Some(pos);
    }

    /// The oldest point goes once the one after it has expired.
    pub fn remove_old(&mut self, now: f32, life: f32) {
        loop {
            let idx = match self.points.len() {
                0 => {
                    self.distance = 0.0;
                    return;
                }
                1 => 0,
                _ => 1,
            };
            if now <= self.points[idx].time + life {
                return;
            }
            self.points.pop_front();
        }
    }

    /// The line's points (the head, then newest to oldest) and width factors at `now`; the
    /// static texture offset, or None when there is nothing to draw.
    pub fn line_points(
        &self,
        now: f32,
        life: f32,
        head: Vec3,
        emitting: bool,
        points: &mut Vec<Vec3>,
        widths: &mut Vec<f32>,
    ) -> Option<f32> {
        points.clear();
        widths.clear();
        let newest = self.points.back()?;
        let flag = |e: bool| if e { 1.0 } else { 0.0 };
        points.push(head);
        widths.push(flag(emitting));
        for p in self.points.iter().rev() {
            points.push(p.pos);
            widths.push(flag(p.emitting));
        }
        let n = points.len();
        if n > 2 {
            let (oldest, second) = (self.points[0].time, self.points[1].time);
            let s = (((now - life) - oldest) / (second - oldest).max(1e-9)).clamp(0.0, 1.0);
            points[n - 1] = points[n - 1] + (points[n - 2] - points[n - 1]) * s;
        }
        Some(self.distance + (head - newest.pos).length())
    }
}

#[cfg(test)]
mod tests;
