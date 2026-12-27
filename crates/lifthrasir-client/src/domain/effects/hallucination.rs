use bevy::core_pipeline::fullscreen_material::{FullscreenMaterial, FullscreenMaterialPlugin};
use bevy::prelude::*;
use bevy::render::RenderApp;
use bevy::render::extract_component::ExtractComponent;
use bevy::render::render_resource::ShaderType;
use bevy::shader::ShaderRef;

use super::ailment_visuals::{AppliedAilments, ailment_visuals};
use crate::domain::camera::components::CameraFollowSettings;
use crate::domain::entities::character::states::status_icons::{
    LocalStatuses, expire_local_statuses, track_local_status_icons,
};
use crate::domain::entities::markers::LocalPlayer;

const EFST_ILLUSION: u32 = 34;

#[derive(Component, Default, Clone, Copy, ExtractComponent, ShaderType)]
#[extract_app(RenderApp)]
struct Hallucination {
    time: f32,
    distortion: f32,
    blindness: f32,
}

impl FullscreenMaterial for Hallucination {
    fn fragment_shader() -> ShaderRef {
        "ro://shaders/hallucination.wesl".into()
    }
}

pub struct HallucinationPlugin;

impl Plugin for HallucinationPlugin {
    fn build(&self, app: &mut App) {
        app.add_plugins(FullscreenMaterialPlugin::<Hallucination>::default())
            .add_systems(
                Update,
                sync_hallucination
                    .after(ailment_visuals)
                    .after(track_local_status_icons)
                    .after(expire_local_statuses),
            );
    }
}

fn sync_hallucination(
    mut commands: Commands,
    statuses: Res<LocalStatuses>,
    time: Res<Time>,
    player: Query<&AppliedAilments, With<LocalPlayer>>,
    cameras: Query<(Entity, Option<&Hallucination>), With<CameraFollowSettings>>,
) {
    let hallucinating = statuses.active.contains_key(&EFST_ILLUSION);
    let blind = player.single().is_ok_and(AppliedAilments::is_blind);
    for (entity, current) in &cameras {
        if hallucinating || blind {
            commands.entity(entity).insert(Hallucination {
                time: time.elapsed_secs(),
                distortion: f32::from(hallucinating),
                blindness: f32::from(blind),
            });
        } else if current.is_some() {
            commands.entity(entity).remove::<Hallucination>();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::entities::character::states::status_icons::ActiveStatus;

    #[test]
    fn blind_only_affects_local_vision_and_clears_on_despawn() {
        use crate::domain::effects::PendingAilments;
        use crate::domain::entities::registry::EntityRegistry;
        use lifthrasir_runtime::audio::events::PlaySkillSfx;
        use net_contract::events::{UnitEntered, UnitLeft, UnitStateChanged};

        let mut app = App::new();
        app.add_plugins((bevy::app::TaskPoolPlugin::default(), AssetPlugin::default()))
            .init_resource::<Time>()
            .init_resource::<LocalStatuses>()
            .init_resource::<PendingAilments>()
            .init_resource::<EntityRegistry>()
            .add_message::<UnitStateChanged>()
            .add_message::<UnitEntered>()
            .add_message::<UnitLeft>()
            .add_message::<PlaySkillSfx>()
            .add_systems(Update, (ailment_visuals, sync_hallucination).chain());
        let camera = app.world_mut().spawn(CameraFollowSettings::default()).id();
        let unit = app.world_mut().spawn_empty().id();
        app.world_mut()
            .resource_mut::<EntityRegistry>()
            .register_entity(7, unit);
        app.world_mut().write_message(UnitStateChanged {
            unit_id: 7,
            body_state: 0,
            health_state: 16,
            effect_state: 0,
            virtue: 0,
        });
        app.update();
        assert!(!app.world().entity(camera).contains::<Hallucination>());
        app.world_mut().entity_mut(unit).insert(LocalPlayer);
        app.update();
        let vision = app.world().get::<Hallucination>(camera).unwrap();
        assert_eq!((vision.blindness, vision.distortion), (1.0, 0.0));
        app.world_mut().despawn(unit);
        app.update();
        assert!(!app.world().entity(camera).contains::<Hallucination>());
    }

    #[test]
    fn hallucination_follows_local_status_and_only_affects_follow_camera() {
        let mut app = App::new();
        app.init_resource::<Time>()
            .init_resource::<LocalStatuses>()
            .add_systems(Update, sync_hallucination);
        let camera = app
            .world_mut()
            .spawn((Camera3d::default(), CameraFollowSettings::default()))
            .id();
        let other = app.world_mut().spawn(Camera3d::default()).id();
        app.world_mut()
            .resource_mut::<LocalStatuses>()
            .active
            .insert(
                EFST_ILLUSION,
                ActiveStatus {
                    total_ms: 0,
                    expires_at: None,
                    permanent: true,
                    source_skill_id: None,
                },
            );
        app.update();
        assert!(app.world().entity(camera).contains::<Hallucination>());
        assert!(!app.world().entity(other).contains::<Hallucination>());
        app.world_mut()
            .resource_mut::<LocalStatuses>()
            .active
            .clear();
        app.update();
        assert!(!app.world().entity(camera).contains::<Hallucination>());
    }
}
