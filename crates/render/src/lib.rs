use glam::{Mat4, Vec2, Vec3};
use glow::HasContext;
use lupa_case::{Mesh, Slice, section::Section};

const IVORY: [f32; 3] = [0.88, 0.848, 0.778];
const CORAL: [f32; 3] = [0.91, 0.45, 0.35];

const VERTEX: &str = "
layout(location=0) in vec3 position;
layout(location=1) in vec3 normal;
layout(location=2) in vec3 color;
uniform mat4 transform;
uniform mat4 model_view;
out vec3 surface_normal;
out vec3 surface_color;
out vec3 surface_position;
void main() {
    gl_Position = transform * vec4(position, 1.);
    surface_normal = mat3(model_view) * normal;
    surface_color = color;
    surface_position = position;
}";

const FRAGMENT: &str = "
in vec3 surface_normal;
in vec3 surface_color;
in vec3 surface_position;
uniform float opacity;
uniform bool flat_color;
uniform vec4 cut_plane;
out vec4 out_color;
void main() {
    if (dot(cut_plane.xyz, surface_position) > cut_plane.w) discard;
    vec3 n = normalize(surface_normal);
    vec3 key_dir = normalize(vec3(-0.52, 0.64, 0.57));
    vec3 fill_dir = normalize(vec3(0.75, -0.12, 0.54));
    float key = max(dot(n, key_dir), 0.);
    float fill = max(dot(n, fill_dir), 0.);
    float rim = pow(1. - max(n.z, 0.), 3.) * max(n.y, 0.);
    vec3 half_vec = normalize(key_dir + vec3(0., 0., 1.));
    float sheen = pow(max(dot(n, half_vec), 0.), 24.) * 0.13 * key;
    vec3 tone = vec3(0.56 + 0.39 * key + 0.13 * fill) + vec3(0.055, 0.074, 0.075) * rim;
    out_color = vec4(flat_color ? surface_color : surface_color * tone + sheen, opacity);
}";

#[derive(Clone, Copy)]
pub struct Orbit {
    pub target: Vec3,
    pub yaw: f32,
    pub pitch: f32,
    pub half_height: f32,
}

impl Orbit {
    pub fn direction(self) -> Vec3 {
        Vec3::new(
            self.yaw.cos() * self.pitch.cos(),
            self.yaw.sin() * self.pitch.cos(),
            self.pitch.sin(),
        )
    }

    pub fn view(self) -> Mat4 {
        Mat4::look_at_rh(self.target + self.direction() * 420.0, self.target, Vec3::Z)
    }

    pub fn project(self, aspect: f32) -> Mat4 {
        let w = self.half_height * aspect;
        let h = self.half_height;
        Mat4::orthographic_rh_gl(-w, w, -h, h, 1.0, 1000.0)
    }

    pub fn fit(self, aspect: f32) -> Self {
        Self {
            half_height: self.half_height / aspect.clamp(0.66, 1.0),
            ..self
        }
    }

    pub fn drag(&mut self, delta: Vec2) {
        self.yaw -= delta.x * 0.008;
        self.pitch = (self.pitch + delta.y * 0.008).clamp(-1.49, 1.49);
    }

    pub fn zoom(&mut self, factor: f32) {
        self.half_height = (self.half_height * factor).clamp(13.0, 240.0);
    }

    pub fn ray(self, aspect: f32, point: Vec2) -> (Vec3, Vec3) {
        let inverse = (self.project(aspect) * self.view()).inverse();
        let near = inverse.project_point3(point.extend(-1.0));
        let far = inverse.project_point3(point.extend(1.0));
        (near, (far - near).normalize())
    }
}

pub fn raycast(
    mesh: &Mesh,
    origin: Vec3,
    direction: Vec3,
    cut: Option<(usize, f32, f32)>,
) -> Option<f32> {
    let mut nearest = f32::INFINITY;
    for face in mesh.indices.chunks_exact(3) {
        let a = Vec3::from_array(mesh.positions[face[0] as usize]);
        let edge1 = Vec3::from_array(mesh.positions[face[1] as usize]) - a;
        let edge2 = Vec3::from_array(mesh.positions[face[2] as usize]) - a;
        let p = direction.cross(edge2);
        let determinant = edge1.dot(p);
        if determinant.abs() < 0.000_001 {
            continue;
        }
        let relative = origin - a;
        let u = relative.dot(p) / determinant;
        if !(0.0..=1.0).contains(&u) {
            continue;
        }
        let q = relative.cross(edge1);
        let v = direction.dot(q) / determinant;
        if v < 0.0 || u + v > 1.0 {
            continue;
        }
        let distance = edge2.dot(q) / determinant;
        if distance >= 0.0
            && distance < nearest
            && cut.is_none_or(|(axis, offset, sign)| {
                ((origin + direction * distance)[axis] - offset) * sign <= 0.001
            })
        {
            nearest = distance;
        }
    }
    nearest.is_finite().then_some(nearest)
}

struct GpuMesh {
    vao: glow::VertexArray,
    vertices: glow::Buffer,
    elements: Option<glow::Buffer>,
    count: i32,
}

impl GpuMesh {
    fn upload(
        gl: &glow::Context,
        data: &[[f32; 9]],
        indices: Option<&[u32]>,
    ) -> Result<Self, String> {
        unsafe {
            let vao = gl.create_vertex_array()?;
            let vertices = gl.create_buffer()?;
            gl.bind_vertex_array(Some(vao));
            gl.bind_buffer(glow::ARRAY_BUFFER, Some(vertices));
            gl.buffer_data_u8_slice(
                glow::ARRAY_BUFFER,
                bytemuck::cast_slice(data),
                glow::STATIC_DRAW,
            );
            for attribute in 0..3 {
                gl.enable_vertex_attrib_array(attribute);
                gl.vertex_attrib_pointer_f32(
                    attribute,
                    3,
                    glow::FLOAT,
                    false,
                    36,
                    attribute as i32 * 12,
                );
            }
            let elements = if let Some(indices) = indices {
                let buffer = gl.create_buffer()?;
                gl.bind_buffer(glow::ELEMENT_ARRAY_BUFFER, Some(buffer));
                gl.buffer_data_u8_slice(
                    glow::ELEMENT_ARRAY_BUFFER,
                    bytemuck::cast_slice(indices),
                    glow::STATIC_DRAW,
                );
                Some(buffer)
            } else {
                None
            };
            gl.bind_vertex_array(None);
            Ok(Self {
                vao,
                vertices,
                elements,
                count: indices.map_or(data.len(), <[u32]>::len) as i32,
            })
        }
    }

    fn anatomy(gl: &glow::Context, mesh: &Mesh, color: [f32; 3]) -> Result<Self, String> {
        let mut normals = vec![Vec3::ZERO; mesh.positions.len()];
        for face in mesh.indices.chunks_exact(3) {
            let a = Vec3::from_array(mesh.positions[face[0] as usize]);
            let b = Vec3::from_array(mesh.positions[face[1] as usize]);
            let c = Vec3::from_array(mesh.positions[face[2] as usize]);
            let normal = (b - a).cross(c - a);
            for index in face {
                normals[*index as usize] += normal;
            }
        }
        let mut vertices = Vec::with_capacity(mesh.positions.len());
        for (&position, normal) in mesh.positions.iter().zip(normals) {
            vertices.push(packed(position, normal.normalize_or_zero(), color));
        }
        Self::upload(gl, &vertices, Some(&mesh.indices))
    }

    fn delete(self, gl: &glow::Context) {
        unsafe {
            gl.delete_vertex_array(self.vao);
            gl.delete_buffer(self.vertices);
            if let Some(buffer) = self.elements {
                gl.delete_buffer(buffer);
            }
        }
    }
}

fn packed(position: [f32; 3], normal: Vec3, color: [f32; 3]) -> [f32; 9] {
    [
        position[0],
        position[1],
        position[2],
        normal.x,
        normal.y,
        normal.z,
        color[0],
        color[1],
        color[2],
    ]
}

pub struct Scene<'a> {
    pub brain_opacity: f32,
    pub show_finding: bool,
    pub plane: Option<(usize, f32)>,
    pub cutaway: Option<(usize, f32)>,
    pub center: Vec3,
    pub extent: Vec3,
    pub marker: Option<Vec3>,
    pub orbit: &'a Orbit,
}

pub struct Renderer {
    gl: glow::Context,
    program: glow::Program,
    transform: Option<glow::UniformLocation>,
    model_view: Option<glow::UniformLocation>,
    opacity: Option<glow::UniformLocation>,
    flat_color: Option<glow::UniformLocation>,
    cut_plane: Option<glow::UniformLocation>,
    brain: Option<GpuMesh>,
    finding: Option<GpuMesh>,
    plane: Option<GpuMesh>,
    marker: Option<GpuMesh>,
    section: Option<GpuMesh>,
    atlas: Vec<GpuMesh>,
}

impl Renderer {
    pub fn new(gl: glow::Context) -> Result<Self, String> {
        #[cfg(target_arch = "wasm32")]
        const PREFIX: &str = "#version 300 es\nprecision highp float;\n";
        #[cfg(not(target_arch = "wasm32"))]
        const PREFIX: &str = "#version 330 core\n";
        unsafe {
            let program = gl.create_program()?;
            for (kind, source) in [
                (glow::VERTEX_SHADER, VERTEX),
                (glow::FRAGMENT_SHADER, FRAGMENT),
            ] {
                let shader = gl.create_shader(kind)?;
                gl.shader_source(shader, &format!("{PREFIX}{source}"));
                gl.compile_shader(shader);
                if !gl.get_shader_compile_status(shader) {
                    let error = gl.get_shader_info_log(shader);
                    gl.delete_shader(shader);
                    gl.delete_program(program);
                    return Err(error);
                }
                gl.attach_shader(program, shader);
                gl.delete_shader(shader);
            }
            gl.link_program(program);
            if !gl.get_program_link_status(program) {
                let error = gl.get_program_info_log(program);
                gl.delete_program(program);
                return Err(error);
            }
            Ok(Self {
                transform: gl.get_uniform_location(program, "transform"),
                model_view: gl.get_uniform_location(program, "model_view"),
                opacity: gl.get_uniform_location(program, "opacity"),
                flat_color: gl.get_uniform_location(program, "flat_color"),
                cut_plane: gl.get_uniform_location(program, "cut_plane"),
                gl,
                program,
                brain: None,
                finding: None,
                plane: None,
                marker: None,
                section: None,
                atlas: Vec::new(),
            })
        }
    }

    pub fn upload_anatomy(&mut self, brain: &Mesh, finding: &Mesh) -> Result<(), String> {
        for previous in [
            self.brain.take(),
            self.finding.take(),
            self.plane.take(),
            self.marker.take(),
        ]
        .into_iter()
        .flatten()
        {
            previous.delete(&self.gl);
        }
        self.brain = Some(GpuMesh::anatomy(&self.gl, brain, IVORY)?);
        self.finding = Some(GpuMesh::anatomy(&self.gl, finding, CORAL)?);
        let square = [[-1., -1., 0.], [1., -1., 0.], [1., 1., 0.], [-1., 1., 0.]]
            .map(|position| packed(position, Vec3::Z, [0.23, 0.54, 0.44]));
        self.plane = Some(GpuMesh::upload(
            &self.gl,
            &square,
            Some(&[0, 1, 2, 0, 2, 3]),
        )?);
        let points = [Vec3::X, Vec3::Y, -Vec3::X, -Vec3::Y, Vec3::Z, -Vec3::Z]
            .map(|position| packed(position.to_array(), position, [0.08, 0.34, 0.28]));
        self.marker = Some(GpuMesh::upload(
            &self.gl,
            &points,
            Some(&[
                0, 1, 4, 1, 2, 4, 2, 3, 4, 3, 0, 4, 1, 0, 5, 2, 1, 5, 3, 2, 5, 0, 3, 5,
            ]),
        )?);
        Ok(())
    }

    pub fn upload_section(
        &mut self,
        section: &Section,
        tissue: Option<&Slice>,
    ) -> Result<(), String> {
        if let Some(previous) = self.section.take() {
            previous.delete(&self.gl);
        }
        let mut vertices = Vec::with_capacity(section.positions.len());
        for (i, triangle) in section.positions.chunks_exact(3).enumerate() {
            let [a, b, c] = [triangle[0], triangle[1], triangle[2]].map(Vec3::from_array);
            let normal = (b - a).cross(c - a).normalize_or_zero();
            for (j, point) in triangle.iter().enumerate() {
                let color = if section.accent[i * 3 + j] {
                    CORAL
                } else if let Some(slice) = tissue {
                    tissue_color(slice, *point)
                } else {
                    IVORY
                };
                vertices.push(packed(*point, normal, color));
            }
        }
        self.section = Some(GpuMesh::upload(&self.gl, &vertices, None)?);
        Ok(())
    }

    pub fn upload_atlas(&mut self, parts: &[(&Mesh, [f32; 3])]) -> Result<(), String> {
        for previous in self.atlas.drain(..) {
            previous.delete(&self.gl);
        }
        for (mesh, color) in parts {
            self.atlas.push(GpuMesh::anatomy(&self.gl, mesh, *color)?);
        }
        Ok(())
    }

    pub fn atlas(&self, size: [u32; 2], orbit: Orbit, visible: &[bool], cut: Option<f32>) {
        self.clear(size);
        let aspect = size[0] as f32 / size[1] as f32;
        let orbit = orbit.fit(aspect);
        if let Some(offset) = cut {
            self.set_cut(2, offset, orbit.direction().z);
        }
        for (mesh, visible) in self.atlas.iter().zip(visible) {
            if *visible {
                self.draw(mesh, orbit.project(aspect), orbit.view(), 1.0, false);
            }
        }
    }

    fn clear(&self, size: [u32; 2]) {
        unsafe {
            self.gl.viewport(0, 0, size[0] as i32, size[1] as i32);
            self.gl.depth_mask(true);
            self.gl.clear_color(0., 0., 0., 0.);
            self.gl
                .clear(glow::COLOR_BUFFER_BIT | glow::DEPTH_BUFFER_BIT);
            self.gl.enable(glow::DEPTH_TEST);
            self.gl.enable(glow::CULL_FACE);
            self.gl.enable(glow::BLEND);
            self.gl.blend_func_separate(
                glow::SRC_ALPHA,
                glow::ONE_MINUS_SRC_ALPHA,
                glow::ONE,
                glow::ONE_MINUS_SRC_ALPHA,
            );
            self.gl.use_program(Some(self.program));
            self.gl
                .uniform_4_f32_slice(self.cut_plane.as_ref(), &[0.; 4]);
        }
    }

    fn set_cut(&self, axis: usize, offset: f32, direction: f32) {
        let sign = if direction >= 0. { 1. } else { -1. };
        let mut plane = [0.; 4];
        plane[axis] = sign;
        plane[3] = sign * offset;
        unsafe {
            self.gl.uniform_4_f32_slice(self.cut_plane.as_ref(), &plane);
        }
    }

    fn draw(
        &self,
        mesh: &GpuMesh,
        projection: Mat4,
        model_view: Mat4,
        opacity: f32,
        flat_color: bool,
    ) {
        unsafe {
            let gl = &self.gl;
            gl.uniform_matrix_4_f32_slice(
                self.transform.as_ref(),
                false,
                &(projection * model_view).to_cols_array(),
            );
            gl.uniform_matrix_4_f32_slice(
                self.model_view.as_ref(),
                false,
                &model_view.to_cols_array(),
            );
            gl.uniform_1_f32(self.opacity.as_ref(), opacity);
            gl.uniform_1_i32(self.flat_color.as_ref(), i32::from(flat_color));
            gl.bind_vertex_array(Some(mesh.vao));
            if mesh.elements.is_some() {
                gl.draw_elements(glow::TRIANGLES, mesh.count, glow::UNSIGNED_INT, 0);
            } else {
                gl.draw_arrays(glow::TRIANGLES, 0, mesh.count);
            }
        }
    }

    pub fn anatomy(&self, size: [u32; 2], scene: Scene<'_>) {
        self.clear(size);
        let aspect = size[0] as f32 / size[1] as f32;
        let orbit = scene.orbit.fit(aspect);
        let view = orbit.view();
        let projection = orbit.project(aspect);
        if let Some((axis, offset)) = scene.cutaway {
            self.set_cut(axis, offset, orbit.direction()[axis]);
        }
        if let Some(brain) = self.brain.as_ref().filter(|_| scene.brain_opacity > 0.0) {
            if scene.brain_opacity < 1.0 {
                // Restrict the translucent surface to the nearest layer.
                unsafe {
                    self.gl.color_mask(false, false, false, false);
                }
                self.draw(brain, projection, view, 1.0, false);
                unsafe {
                    self.gl.color_mask(true, true, true, true);
                    self.gl.depth_func(glow::LEQUAL);
                    self.gl.depth_mask(false);
                }
                self.draw(brain, projection, view, scene.brain_opacity, false);
                unsafe {
                    self.gl.depth_mask(true);
                    self.gl.depth_func(glow::LESS);
                    self.gl.clear(glow::DEPTH_BUFFER_BIT);
                }
            } else {
                self.draw(brain, projection, view, 1.0, false);
            }
        }
        if let Some(finding) = self.finding.as_ref().filter(|_| scene.show_finding) {
            self.draw(finding, projection, view, 1.0, false);
        }
        unsafe {
            self.gl
                .uniform_4_f32_slice(self.cut_plane.as_ref(), &[0.; 4]);
        }
        if let (Some((axis, offset)), Some(plane)) = (scene.plane, self.plane.as_ref()) {
            let [a, b] = match axis {
                0 => [1, 2],
                1 => [0, 2],
                _ => [0, 1],
            };
            let mut center = scene.center;
            center[axis] = offset;
            let model = Mat4::from_cols(
                (Vec3::AXES[a] * scene.extent[a] * 0.55).extend(0.0),
                (Vec3::AXES[b] * scene.extent[b] * 0.55).extend(0.0),
                Vec3::AXES[axis].extend(0.0),
                center.extend(1.0),
            );
            unsafe {
                self.gl.disable(glow::CULL_FACE);
                self.gl.depth_mask(false);
                self.gl.disable(glow::DEPTH_TEST);
            }
            self.draw(plane, projection, view * model, 0.19, true);
            unsafe {
                self.gl.enable(glow::DEPTH_TEST);
            }
        }
        if let (Some(point), Some(marker)) = (scene.marker, self.marker.as_ref()) {
            let model = Mat4::from_scale_rotation_translation(
                Vec3::splat(1.7),
                glam::Quat::IDENTITY,
                point,
            );
            unsafe {
                self.gl.disable(glow::DEPTH_TEST);
            }
            self.draw(marker, projection, view * model, 1.0, true);
        }
    }

    pub fn print_preview(&self, size: [u32; 2], orbit: Orbit) {
        self.clear(size);
        let Some(section) = &self.section else {
            return;
        };
        let aspect = size[0] as f32 / size[1] as f32;
        let orbit = orbit.fit(aspect);
        self.draw(section, orbit.project(aspect), orbit.view(), 1.0, false);
    }
}

impl Drop for Renderer {
    fn drop(&mut self) {
        for mesh in self.atlas.drain(..) {
            mesh.delete(&self.gl);
        }
        for mesh in [
            self.brain.take(),
            self.finding.take(),
            self.plane.take(),
            self.marker.take(),
            self.section.take(),
        ]
        .into_iter()
        .flatten()
        {
            mesh.delete(&self.gl);
        }
        unsafe {
            self.gl.delete_program(self.program);
        }
    }
}

fn tissue_color(slice: &Slice, [x, y, z]: [f32; 3]) -> [f32; 3] {
    let u = (x / slice.spacing_mm[0] + (slice.width - 1) as f32 * 0.5)
        .round()
        .clamp(0., (slice.width - 1) as f32) as usize;
    let v = ((slice.height - 1) as f32 * 0.5 - y / slice.spacing_mm[1])
        .round()
        .clamp(0., (slice.height - 1) as f32) as usize;
    let signal = (f32::from(slice.intensity[v * slice.width + u]) / 255.0).sqrt();
    let dark = Vec3::new(0.36, 0.235, 0.248);
    let light = Vec3::new(0.99, 0.84, 0.73);
    let scale = if z > 0. { 1.0 } else { 0.82 };
    (dark.lerp(light, signal) * scale).to_array()
}
