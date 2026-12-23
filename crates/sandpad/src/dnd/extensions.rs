//! FD-bearing extension messages and the constructors leading to them.
//! Other payloads pass through unchanged. Indices follow the request and
//! event lists in the Wayland, wayland-protocols, wlroots and Plasma XML.

use super::Direction::{self, ToBox, ToHost};

pub(super) fn descriptors(direction: Direction, interface: &str, opcode: u16) -> usize {
    match (direction, interface, opcode) {
        (ToHost, "wp_security_context_manager_v1", 1) => 2,
        (
            ToHost,
            "wl_shm"
            | "zwp_virtual_keyboard_v1"
            | "zwlr_gamma_control_v1"
            | "zwp_primary_selection_offer_v1"
            | "gtk_primary_selection_offer"
            | "zwlr_data_control_offer_v1"
            | "ext_data_control_offer_v1",
            0,
        )
        | (
            ToHost,
            "wl_data_offer"
            | "zwp_linux_buffer_params_v1"
            | "zwp_linux_surface_synchronization_v1"
            | "wp_image_description_creator_icc_v1",
            1,
        )
        | (ToHost, "wp_linux_drm_syncobj_manager_v1", 2)
        | (ToHost, "org_kde_plasma_window", 8)
        | (ToHost, "wl_drm", 3)
        | (
            ToBox,
            "wl_keyboard"
            | "zwp_input_method_keyboard_grab_v2"
            | "zwp_primary_selection_source_v1"
            | "gtk_primary_selection_source"
            | "zwlr_data_control_source_v1"
            | "ext_data_control_source_v1"
            | "zwp_linux_buffer_release_v1"
            | "wp_drm_lease_device_v1"
            | "wp_drm_lease_v1"
            | "org_kde_kwin_remote_buffer",
            0,
        )
        | (
            ToBox,
            "wl_data_source"
            | "zwp_linux_dmabuf_feedback_v1"
            | "zwlr_export_dmabuf_frame_v1"
            | "wp_image_description_info_v1",
            1,
        ) => 1,
        _ => 0,
    }
}

/// Only track constructors of interfaces that can lead to descriptor
/// traffic. The second component is the new_id argument's word offset.
pub(super) fn child(
    direction: Direction,
    interface: &str,
    opcode: u16,
) -> Option<(&'static str, usize)> {
    let name = match (direction, interface, opcode) {
        (ToHost, "wl_display", 1) => "wl_registry",
        (ToHost, "wl_seat", 1) | (ToHost, "zwp_input_method_context_v1", 9) => "wl_keyboard",
        (ToHost, "wl_data_device_manager", 0) => "wl_data_source",
        (ToHost, "wl_data_device_manager", 1) => "wl_data_device",
        (ToBox, "wl_data_device", 0) => "wl_data_offer",
        (ToHost, "zwp_linux_dmabuf_v1", 1) => "zwp_linux_buffer_params_v1",
        (ToHost, "zwp_linux_dmabuf_v1", 2 | 3) => "zwp_linux_dmabuf_feedback_v1",
        (ToHost, "zwp_linux_explicit_synchronization_v1", 1) => {
            "zwp_linux_surface_synchronization_v1"
        }
        (ToHost, "zwp_linux_surface_synchronization_v1", 2) => "zwp_linux_buffer_release_v1",
        (ToHost, "zwp_primary_selection_device_manager_v1", 0) => "zwp_primary_selection_source_v1",
        (ToHost, "zwp_primary_selection_device_manager_v1", 1) => "zwp_primary_selection_device_v1",
        (ToBox, "zwp_primary_selection_device_v1", 0) => "zwp_primary_selection_offer_v1",
        (ToHost, "gtk_primary_selection_device_manager", 0) => "gtk_primary_selection_source",
        (ToHost, "gtk_primary_selection_device_manager", 1) => "gtk_primary_selection_device",
        (ToBox, "gtk_primary_selection_device", 0) => "gtk_primary_selection_offer",
        (ToHost, "ext_data_control_manager_v1", 0) => "ext_data_control_source_v1",
        (ToHost, "ext_data_control_manager_v1", 1) => "ext_data_control_device_v1",
        (ToBox, "ext_data_control_device_v1", 0) => "ext_data_control_offer_v1",
        (ToHost, "zwlr_data_control_manager_v1", 0) => "zwlr_data_control_source_v1",
        (ToHost, "zwlr_data_control_manager_v1", 1) => "zwlr_data_control_device_v1",
        (ToBox, "zwlr_data_control_device_v1", 0) => "zwlr_data_control_offer_v1",
        (ToHost, "zwlr_export_dmabuf_manager_v1", 0) => "zwlr_export_dmabuf_frame_v1",
        (ToHost, "zwlr_gamma_control_manager_v1", 0) => "zwlr_gamma_control_v1",
        (ToHost, "wp_drm_lease_device_v1", 0) => "wp_drm_lease_request_v1",
        (ToHost, "wp_drm_lease_request_v1", 1) => "wp_drm_lease_v1",
        (ToHost, "wp_color_manager_v1", 1) => "wp_color_management_output_v1",
        (ToHost, "wp_color_manager_v1", 3) => "wp_color_management_surface_feedback_v1",
        (ToHost, "wp_color_manager_v1", 4) => "wp_image_description_creator_icc_v1",
        (ToHost, "wp_color_manager_v1", 5) => "wp_image_description_creator_params_v1",
        (ToHost, "wp_color_manager_v1", 6..=8)
        | (ToHost, "wp_color_management_output_v1", 1)
        | (ToHost, "wp_color_management_surface_feedback_v1", 1 | 2)
        | (
            ToHost,
            "wp_image_description_creator_icc_v1" | "wp_image_description_creator_params_v1",
            0,
        ) => "wp_image_description_v1",
        (ToHost, "wp_image_description_v1", 1) => "wp_image_description_info_v1",
        (ToHost, "org_kde_kwin_remote_access_manager", 0) => "org_kde_kwin_remote_buffer",
        (ToHost, "org_kde_plasma_window_management", 1 | 2) => "org_kde_plasma_window",
        (ToHost, "zwp_virtual_keyboard_manager_v1", 0) => {
            return Some(("zwp_virtual_keyboard_v1", 1))
        }
        (ToHost, "zwp_input_method_manager_v2", 0) => return Some(("zwp_input_method_v2", 1)),
        (ToHost, "zwp_input_method_v2", 5) => "zwp_input_method_keyboard_grab_v2",
        (ToBox, "zwp_input_method_v1", 0) => "zwp_input_method_context_v1",
        _ => return None,
    };
    Some((name, 0))
}
