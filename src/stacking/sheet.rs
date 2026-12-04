//! Voxel models and the slice sheets cut from them.
//!
//! A slice sheet is a stack of top-down layers, ground slice first. In every
//! slice the object faces down (+y, the last row), which is the convention the
//! rasterizer and the turn math rely on.

pub type Rgba = [u8; 4];

pub const CLEAR: Rgba = [0, 0, 0, 0];

/// One cell of a voxel model.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Voxel {
    pub color: Rgba,
    /// Emissive voxels (lights, lit windows, neon) ignore shading.
    pub emissive: bool,
}

impl Voxel {
    pub const fn solid(r: u8, g: u8, b: u8) -> Self {
        Self { color: [r, g, b, 255], emissive: false }
    }

    pub const fn glow(r: u8, g: u8, b: u8) -> Self {
        Self { color: [r, g, b, 255], emissive: true }
    }
}

/// A dense voxel grid: `w` columns (x), `d` rows (y, front is `d - 1`), `h` layers (z).
#[derive(Clone, Debug)]
pub struct VoxelModel {
    pub w: usize,
    pub d: usize,
    pub h: usize,
    cells: Vec<Option<Voxel>>,
}

impl VoxelModel {
    pub fn new(w: usize, d: usize, h: usize) -> Self {
        assert!(w > 0 && d > 0 && h > 0, "voxel model must not be empty");
        Self { w, d, h, cells: vec![None; w * d * h] }
    }

    fn index(&self, x: usize, y: usize, z: usize) -> usize {
        (z * self.d + y) * self.w + x
    }

    pub fn get(&self, x: usize, y: usize, z: usize) -> Option<Voxel> {
        if x < self.w && y < self.d && z < self.h {
            self.cells[self.index(x, y, z)]
        } else {
            None
        }
    }

    /// Sets a voxel; coordinates outside the model are ignored so generators can
    /// draw shapes that clip at the edges.
    pub fn set(&mut self, x: i32, y: i32, z: i32, voxel: Option<Voxel>) {
        if x < 0 || y < 0 || z < 0 {
            return;
        }
        let (x, y, z) = (x as usize, y as usize, z as usize);
        if x < self.w && y < self.d && z < self.h {
            let i = self.index(x, y, z);
            self.cells[i] = voxel;
        }
    }

    /// Fills the inclusive box `[x0, x1] x [y0, y1] x [z0, z1]`.
    #[allow(clippy::too_many_arguments)]
    pub fn fill(&mut self, x0: i32, x1: i32, y0: i32, y1: i32, z0: i32, z1: i32, voxel: Voxel) {
        for z in z0..=z1 {
            for y in y0..=y1 {
                for x in x0..=x1 {
                    self.set(x, y, z, Some(voxel));
                }
            }
        }
    }

    /// Cuts the model into slices. Voxels with nothing above them get the top
    /// shade; buried voxels get a side shade that darkens towards the ground,
    /// which reads as ambient occlusion once the slices are stacked.
    pub fn to_slice_sheet(&self) -> SliceSheet {
        let mut sheet = SliceSheet::empty(self.w, self.d, self.h);
        for z in 0..self.h {
            for y in 0..self.d {
                for x in 0..self.w {
                    let Some(voxel) = self.get(x, y, z) else { continue };
                    let color = if voxel.emissive {
                        voxel.color
                    } else if self.get(x, y, z + 1).is_none() {
                        shade(voxel.color, 1.08)
                    } else {
                        let height = z as f32 / self.h.max(2) as f32;
                        shade(voxel.color, 0.62 + 0.3 * height)
                    };
                    sheet.set(z, x, y, color);
                }
            }
        }
        sheet
    }
}

fn shade(color: Rgba, factor: f32) -> Rgba {
    let scale = |c: u8| (c as f32 * factor).round().clamp(0.0, 255.0) as u8;
    [scale(color[0]), scale(color[1]), scale(color[2]), color[3]]
}

/// `count` slices of `w x h` pixels, ground slice first.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SliceSheet {
    pub w: usize,
    pub h: usize,
    pub count: usize,
    pixels: Vec<Rgba>,
}

impl SliceSheet {
    pub fn empty(w: usize, h: usize, count: usize) -> Self {
        Self { w, h, count, pixels: vec![CLEAR; w * h * count] }
    }

    pub fn get(&self, z: usize, x: usize, y: usize) -> Rgba {
        self.pixels[(z * self.h + y) * self.w + x]
    }

    pub fn set(&mut self, z: usize, x: usize, y: usize, color: Rgba) {
        let i = (z * self.h + y) * self.w + x;
        self.pixels[i] = color;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn top_voxels_are_brighter_than_buried_ones() {
        let mut model = VoxelModel::new(1, 1, 3);
        model.fill(0, 0, 0, 0, 0, 2, Voxel::solid(100, 100, 100));
        let sheet = model.to_slice_sheet();
        assert!(sheet.get(2, 0, 0)[0] > sheet.get(1, 0, 0)[0]);
        assert!(sheet.get(1, 0, 0)[0] > sheet.get(0, 0, 0)[0]);
    }

    #[test]
    fn emissive_voxels_keep_their_color() {
        let mut model = VoxelModel::new(1, 1, 2);
        model.set(0, 0, 0, Some(Voxel::glow(255, 190, 90)));
        model.set(0, 0, 1, Some(Voxel::solid(10, 10, 10)));
        assert_eq!(model.to_slice_sheet().get(0, 0, 0), [255, 190, 90, 255]);
    }

    #[test]
    fn writes_outside_the_model_are_ignored() {
        let mut model = VoxelModel::new(2, 2, 2);
        model.fill(-3, 5, -3, 5, -1, 0, Voxel::solid(1, 2, 3));
        assert_eq!(model.get(1, 1, 0), Some(Voxel::solid(1, 2, 3)));
        assert_eq!(model.get(1, 1, 1), None);
    }
}
