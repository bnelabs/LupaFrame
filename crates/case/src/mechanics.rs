use std::collections::BTreeMap;

use glam::{DMat3, DVec3};

use crate::Mesh;

pub const WIDTH_MM: f64 = 36.0;
pub const HEIGHT_MM: f64 = 60.0;

pub struct Specimen {
    nodes: Vec<DVec3>,
    displacement: Vec<DVec3>,
    surface: Vec<u32>,
    top: Vec<(usize, f64)>,
}

impl Specimen {
    pub fn solve(poisson: f64) -> Result<Self, &'static str> {
        if !(0.0..0.49).contains(&poisson) {
            return Err("Choose a Poisson ratio from 0 to 0.49.");
        }
        const NX: usize = 4;
        const NY: usize = 4;
        const NZ: usize = 6;
        let id = |i, j, k| (k * (NY + 1) + j) * (NX + 1) + i;
        let mut nodes = Vec::new();
        for k in 0..=NZ {
            for j in 0..=NY {
                for i in 0..=NX {
                    nodes.push(DVec3::new(
                        (i as f64 / NX as f64 - 0.5) * WIDTH_MM,
                        (j as f64 / NY as f64 - 0.5) * WIDTH_MM,
                        (k as f64 / NZ as f64 - 0.5) * HEIGHT_MM,
                    ));
                }
            }
        }
        let bottom = (NX + 1) * (NY + 1);
        let dofs = (nodes.len() - bottom) * 3;
        let mut stiffness = vec![0.0; dofs * dofs];
        let mut surface = BTreeMap::<[usize; 3], Option<[usize; 3]>>::new();
        let mut total_volume = 0.0;
        let mu = 1.0 / (2.0 * (1.0 + poisson));
        let lambda = poisson / ((1.0 + poisson) * (1.0 - 2.0 * poisson));
        let paths = [
            [0, 1, 2],
            [0, 2, 1],
            [1, 0, 2],
            [1, 2, 0],
            [2, 0, 1],
            [2, 1, 0],
        ];
        for k in 0..NZ {
            for j in 0..NY {
                for i in 0..NX {
                    for permutation in paths {
                        let mut corner = [i, j, k];
                        let mut tet = [0; 4];
                        tet[0] = id(i, j, k);
                        for (node, axis) in tet[1..].iter_mut().zip(permutation) {
                            corner[axis] += 1;
                            *node = id(corner[0], corner[1], corner[2]);
                        }
                        let [a, b, c, d] = tet.map(|node| nodes[node]);
                        let jacobian = DMat3::from_cols(b - a, c - a, d - a);
                        let volume = jacobian.determinant().abs() / 6.0;
                        total_volume += volume;
                        let gradients = jacobian.inverse().transpose();
                        let gradient = [
                            -gradients.x_axis - gradients.y_axis - gradients.z_axis,
                            gradients.x_axis,
                            gradients.y_axis,
                            gradients.z_axis,
                        ];
                        for (a, &node_a) in
                            tet.iter().enumerate().filter(|(_, node)| **node >= bottom)
                        {
                            for (b, &node_b) in
                                tet.iter().enumerate().filter(|(_, node)| **node >= bottom)
                            {
                                let [ga, gb] = [gradient[a], gradient[b]];
                                for row in 0..3 {
                                    for col in 0..3 {
                                        let p = (node_a - bottom) * 3 + row;
                                        let q = (node_b - bottom) * 3 + col;
                                        let dot = if row == col { ga.dot(gb) } else { 0.0 };
                                        stiffness[p * dofs + q] += volume
                                            * (mu * (dot + ga[col] * gb[row])
                                                + lambda * ga[row] * gb[col]);
                                    }
                                }
                            }
                        }
                        for omitted in 0..4 {
                            let mut face = [
                                tet[(omitted + 1) % 4],
                                tet[(omitted + 2) % 4],
                                tet[(omitted + 3) % 4],
                            ];
                            let [a, b, c] = face.map(|node| nodes[node]);
                            if (b - a).cross(c - a).dot(nodes[tet[omitted]] - a) > 0.0 {
                                face.swap(1, 2);
                            }
                            let mut key = face;
                            key.sort_unstable();
                            surface
                                .entry(key)
                                .and_modify(|entry| *entry = None)
                                .or_insert(Some(face));
                        }
                    }
                }
            }
        }
        if (total_volume - WIDTH_MM * WIDTH_MM * HEIGHT_MM).abs() > 1e-5 {
            return Err("The specimen mesh does not close.");
        }
        let faces: Vec<_> = surface.into_values().flatten().collect();
        let mut weights = BTreeMap::new();
        for face in &faces {
            if face.iter().all(|&node| nodes[node].z == HEIGHT_MM * 0.5) {
                let [a, b, c] = face.map(|node| nodes[node]);
                let fraction = (b - a).cross(c - a).length() / (6.0 * WIDTH_MM * WIDTH_MM);
                for &node in face {
                    *weights.entry(node).or_insert(0.0) += fraction;
                }
            }
        }
        let top: Vec<(usize, f64)> = weights.into_iter().collect();
        let mut force = vec![0.0; dofs];
        for (node, weight) in &top {
            force[(node - bottom) * 3 + 2] = -weight;
        }
        let solution = solve_spd(&stiffness, &force)?;
        let mut displacement = vec![DVec3::ZERO; bottom];
        displacement.extend(
            solution
                .chunks_exact(3)
                .map(|v| DVec3::new(v[0], v[1], v[2])),
        );
        Ok(Self {
            nodes,
            displacement,
            surface: faces
                .into_iter()
                .flatten()
                .map(|node| node as u32)
                .collect(),
            top,
        })
    }

    pub fn compression_mm(&self, force_n: f64, modulus_kpa: f64) -> f64 {
        let load = 1000.0 * force_n / modulus_kpa;
        -load
            * self
                .top
                .iter()
                .map(|&(index, weight)| self.displacement[index].z * weight)
                .sum::<f64>()
    }

    pub fn mesh(&self, force_n: f64, modulus_kpa: f64) -> Mesh {
        let load = 1000.0 * force_n / modulus_kpa;
        let positions = self
            .nodes
            .iter()
            .zip(&self.displacement)
            .map(|(pos, offset)| (pos + offset * load).as_vec3().to_array())
            .collect();
        Mesh {
            positions,
            indices: self.surface.clone(),
        }
    }
}

fn solve_spd(matrix: &[f64], load: &[f64]) -> Result<Vec<f64>, &'static str> {
    let n = load.len();
    let dot = |a: &[f64], b: &[f64]| -> f64 { a.iter().zip(b).map(|(x, y)| x * y).sum() };
    let mut x = vec![0.0; n];
    let mut residual = load.to_vec();
    let mut preconditioned: Vec<_> = (0..n).map(|i| residual[i] / matrix[i * n + i]).collect();
    let mut direction = preconditioned.clone();
    let mut previous = dot(&residual, &preconditioned);
    let mut product = vec![0.0; n];
    let threshold = dot(load, load) * 1e-18;
    for _ in 0..n * 4 {
        for (i, row) in matrix.chunks_exact(n).enumerate() {
            product[i] = dot(row, &direction);
        }
        let step = previous / dot(&direction, &product);
        for i in 0..n {
            x[i] += step * direction[i];
            residual[i] -= step * product[i];
        }
        if dot(&residual, &residual) < threshold {
            return Ok(x);
        }
        for i in 0..n {
            preconditioned[i] = residual[i] / matrix[i * n + i];
        }
        let next = dot(&residual, &preconditioned);
        for i in 0..n {
            direction[i] = preconditioned[i] + next / previous * direction[i];
        }
        previous = next;
    }
    Err("The finite-element solution did not converge.")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn uniform_axial_load_matches_the_elastic_bar_solution() {
        let specimen = Specimen::solve(0.0).unwrap();
        let analytic = 2.0 * HEIGHT_MM / (WIDTH_MM.powi(2) * 0.100);
        let measured = specimen.compression_mm(2.0, 100.0);
        assert!((analytic - measured).abs() < 1e-7);
        assert_eq!(specimen.compression_mm(0.0, 100.0), 0.0);
    }
}
