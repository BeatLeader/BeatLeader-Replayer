use super::Renderer;
use crate::env::EnvBox;
use glam::Mat4;

impl Renderer {
    pub fn editor_env_boxes(&self) -> Vec<EnvBox> {
        match (&self.env, &self.pack_tables) {
            (Some(env), Some(t)) => env.editor_boxes(&t.meshes),
            _ => Vec::new(),
        }
    }

    pub fn editor_env_subtree_boxes(&self, instance: u32, node: u32) -> Vec<EnvBox> {
        match (&self.env, &self.pack_tables) {
            (Some(env), Some(t)) => env.editor_subtree_boxes(&t.meshes, instance, node),
            _ => Vec::new(),
        }
    }

    pub fn editor_env_subtree_light_boxes(&self, instance: u32, node: u32) -> Vec<EnvBox> {
        match (&self.env, &self.pack_tables) {
            (Some(env), Some(t)) => env.editor_subtree_light_boxes(&t.meshes, instance, node),
            _ => Vec::new(),
        }
    }

    /// (world, parent world).
    pub fn editor_env_node(&self, instance: u32, node: u32) -> Option<(Mat4, Mat4)> {
        self.env.as_ref()?.editor_node(instance, node)
    }

    pub fn editor_env_local(&self, instance: u32, node: u32) -> Option<Mat4> {
        self.env.as_ref()?.editor_local(instance, node)
    }

    pub fn editor_env_set_local(&mut self, instance: u32, node: u32, local: Mat4) -> bool {
        self.env
            .as_mut()
            .is_some_and(|env| env.editor_set_local(instance, node, local))
    }

    pub fn editor_env_flush(&mut self, queue: &wgpu::Queue) {
        if let Some(env) = &mut self.env {
            env.editor_flush(queue);
        }
    }
}
