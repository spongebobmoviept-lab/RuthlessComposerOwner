//! What Undo can say about each op that writes: it answers with its way back, it can never be taken back (and why), or there
//! is nothing about it to take back.
//!
//! A change without a way back leaves a mark in the undo list ([`crate::Step::is_mark`]), so that Undo never quietly takes
//! back the change before it as if it was the last one. Whoever adds an op adds it here: a test in `c4-mcp` walks all of
//! them and fails for one that is not.

use crate::{json, program::OpFuture, AreaResult, OpInfo, Value};

/// What there is to take back.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Way {
    /// The answer holds `undo` whenever something was changed. When it does not (or it is empty), the change cannot be
    /// taken back, and `no_undo` of the answer can say why.
    Back,
    /// It cannot be taken back, for this reason.
    Never(&'static str),
    /// It does something now, asks, or writes a copy: nothing that was there before is changed.
    Acts,
    /// It is about this program and its files on this computer, not about the project.
    Here,
}
use Way::*;

type Row = (&'static str, Way, &'static str);
const DRIVER: &str = "only the driver knows what it did";
const GONE: &str = "what was deleted cannot be read back from the controller";
const SECRET: &str = "the old password cannot be read";
const ACCOUNT: &str = "it was done in the Control4 account";
const CLOUD: &str = "it was done in OvrC, not in the project; what OvrC can put back has its own button there";
const LOST: &str = "a deleted thing of OvrC cannot be made again from here";
const NET: &str = "it was done on a device of the network, not in the project";
const WHOLE: &str = "it replaced the whole project; the backup that was made before it brings the old one back";
const CONTROLLER: &str = "it was done to the controller itself, not to the project";
const FILES: &str = "it deleted files";

/// Area, what is true for these ops, and their names.
#[rustfmt::skip]
const TABLE: &[Row] = &[
    ("system", Back, "add_location add_device rename move copy remove put_back replace take_back set_property set_setup set_many apply_settings set_engraving apply_defaults add_preset set_preset remove_preset set_button add_button arrange_buttons remove_button put_back_buttons link engrave_names set_room_menu show_in copy_room_menus set_room set_light set_group set_zone set_panel_screen set_schedule set_information set_project set_place"),
    ("system", Never(DRIVER), "run_action run_lua"),
    ("system", Acts, "identify light_command"),
    // Owner mode: trusting/untrusting this computer is done to the controller's own trust store, not the project,
    // so the project Undo cannot take it back — the "Remove this computer" button is the way back.
    #[cfg(feature = "owner")]
    ("system", Never(CONTROLLER), "patch unpatch"),

    ("connections", Back, "connect disconnect connect_many disconnect_many network_set network_clear network_clear_all"),
    ("connections", Acts, "identify identify_cancel"),

    ("programming", Back, "add_step update_step join_condition set_condition set_kind enable_step move_step remove_step replace_device enable_event set_owner delay_to_timer clear_event copy_steps paste restore"),
    ("programming", Acts, "ai_ask execute press run_steps"),

    ("agents", Back, "scene_add scene_duplicate scene_rename scene_delete entry_back scene_set scene_colors_put scene_toggle_set scene_lock_loads scene_members_add scene_member_remove scene_lights_put scene_member_set scene_element_add scene_element_remove scene_element_set scene_toggle_create scene_capture scene_apply scene_import scene_rooms_set"),
    ("agents", Back, "schedule_save schedule_delete timer_add timer_modify timer_delete variable_add variable_set variable_rename agent_add setting_set macro_add macro_delete button_screen_add button_screen_set button_screen_remove backup_set history_set user_add access_set volume_limit_set"),
    ("agents", Back, "intercom_ring_set intercom_group_save intercom_group_remove intercom_device_save server_event daylight_save daylight_remove color_order doorbells_set screensaver_photo_add screensaver_set touch_screen_set announcement_save announcement_remove announcement_file_add"),
    ("agents", Back, "wake_save wake_remove wake_switch message_save message_remove media_scene_save media_scene_remove service_save service_remove service_order property_set"),
    ("agents", Never("the lines and conditions that used the variable went with it"), "variable_remove"),
    ("agents", Never("everything that was set up in the agent went with it"), "agent_remove"),
    ("agents", Never("its password went with it"), "intercom_device_remove"),
    ("agents", Never("the password, the favorites and the preferences of the user went with it"), "user_remove"),
    ("agents", Never(SECRET), "user_password"),
    ("agents", Never("the old code cannot be read"), "access_code_set"),
    ("agents", Never("the presets that were there were replaced"), "color_import"),
    ("agents", Never("each room has its own favorites, and what they were is not kept"), "favorites"),
    ("agents", Never(DRIVER), "agent_action"),
    ("agents", Never(FILES), "screensaver_photo_remove announcement_file_remove"),
    ("agents", Acts, "scene_run scene_sync scene_ramp scene_export timer_run macro_run session_set sessions_off daylight_run color_export doorbell_test announcement_run wake_run message_send media_scene_run"),

    ("navigator", Back, "menu_set menu_apply"),
    ("navigator", Never("a room keeps an order of its own once it has one"), "menu_make"),
    ("navigator", Acts, "light light_color lights_all climate fan shade shades_all lock relay alarm keypad select room_off play restore volume mute key"),

    ("media", Back, "media_add media_edit media_remove media_clear media_import playlist_add playlist_rename playlist_remove playlist_songs room_volumes sessions_threshold recent_setting"),
    ("media", Never(GONE), "recent_clear"),

    ("find", Back, "swap copy_events macro_add macro_rename macro_delete macro_step restore"),
    ("find", Acts, "macro_run"),
    ("find", Here, "history_mark"),

    ("drivers", Back, "add_device this_is set_property install uninstall auto_update_set auto_update_choose workshop_place"),
    ("drivers", Never("what was set in the device and its connections went with it"), "remove_device"),
    ("drivers", Never("put the driver files back one by one with Another version"), "auto_update_run"),
    ("drivers", Never(DRIVER), "run_action"),
    ("drivers", Acts, "workshop_unplace workshop_test"),
    ("drivers", Here, "folder_add folder_remove pin unpin save_from_controller download shelf_folder import copy_out library_backup export_as workshop_new workshop_codes_save workshop_edit workshop_copy workshop_add workshop_forget workshop_save workshop_file_add workshop_file_remove workshop_part workshop_ai_ask workshop_ai_back workshop_pack workshop_release"),
    ("drivers", Never(FILES), "shelf_remove"),

    ("tools", Back, "controller_log_level controller_service controller_logs_all controller_time_source"),
    ("tools", Never(CONTROLLER), "toolbox_run toolbox_erase toolbox_patch_install controller_clock_set controller_address update_start"),
    ("tools", Never("nobody can say what a call by hand changed"), "call device_command lua_run"),
    ("tools", Never(WHOLE), "restore_start project_clear"),
    ("tools", Never(ACCOUNT), "account_answer"),
    ("tools", Acts, "controller_restart controller_reboot update_cancel account_ask"),
    ("tools", Back, "backup_note"),
    ("tools", Never(FILES), "backup_delete"),

    ("session", Never(WHOLE), "project_restore"),
    ("session", Acts, "refresh_navigators"),
    ("session", Here, "connect connect_remote reconnect disconnect forget_system look_only allow_changes account_login account_logout ai_access"),

    ("plan", Back, "keep change rack_fill ports_fill remove rename take extras_take"),
    ("plan", Never(WHOLE), "load"),
    ("plan", Never("the extra layers that were on the controller were replaced"), "push_extras"),
    ("plan", Here, "blueprint_file papers_save ai_start ai_stop save source_add"),

    ("migrate", Never("Take it back on the page of the move: that starts the old controller again"), "run resume"),
    ("migrate", Never("it was the way back of a move"), "rollback"),
    ("migrate", Here, "put_away"),

    ("docs", Here, "support_sign_out note_set save_for_project save_all save_stop forget"),
    // The window itself: its look, its settings and its list of systems.
    ("shell", Here, "connect disconnect forget_system move_system account_sign_out remote_add remote_remove remote_connect theme_set theme_rename theme_remove settings_set run"),
    ("lab", Here, "virtual_start virtual_stop"),
    ("ai", Here, "choose sign_in ask stop forget"),

    ("net", Never(NET), "lease_fix lease_free unifi_address_fix unifi_address_free file_put"),
    ("net", Acts, "camera_move camera_sign_in_project outlet_set unifi_restart unifi_network_restart sip_call_test term_send wake web_request"),

    // Most of these only put a question before the person; `answer` is what does it.
    ("ovrc", Acts, "restart outlet_set outlet_network register_code device_change device_room device_bell house_bell device_web outlet_change outlets_back names_write ports_back port_change port_restart unit_restart line_test device_forget hub_log map_look notices_seen port_power reserve reservations_back hub_watch auto_claim filter_change outlets_restart battery_alarm voltage_range local_control sensor_change button_name button_press wifi_radio wifi_radio_back wifi_best routine_add routine_change routine_set cec_set program_set program_log_level controller_check_in controller_sync controller_logs controller_command cloud_backup_now cloud_backup_clock room_add room_rename rooms_take camera_set camera_back camera_picture_reset camera_move camera_do camera_siren camera_name bridge_area cameras_ask_access av_set av_back av_do av_wall_new av_profile_new av_message_new client_invite_again client_buttons button_new button_change button_place button_run plan_mail_again customer_data colleague_mail_again my_settings_set banner_seen password_lost code_sure house_link_set bulb_flash lynk_set lutron_remote takeover_start takeover_finish takeover_cleanup customer_new location_new location_scan location_delete customer_delete hub_claim device_move pending_accept pending_deny account_resolve unregister register register_again register_new account_move customer_change location_change director_on handoff_send handoff_cancel"),
    ("ovrc", Never(CLOUD), "answer names_network port_network range_change vlan_change firewall_change forward_change internet_change auto_restart network_back address_change hub_clock self_restart self_restart_host self_restart_rule self_restart_times timer_set battery_change alarm_change button_empty power_back wifi_net_change wifi_net_new wifi_net_back wifi_apply wifi_share wifi_group_pause camera_messages recorder_raid recorder_users av_set_own av_sound_new av_sign_in_set av_key_set client_invite client_reach client_change group_new group_change colleague_change dealer_link company_change company_logo"),
    ("ovrc", Never(LOST), "wifi_net_delete routine_delete room_delete camera_delete recorder_erase recorder_raid_new recorder_raid_delete cameras_hand_over av_delete client_delete button_delete group_delete colleague_delete company_owner dealer_unlink company_logo_delete house_link_delete"),
    ("ovrc", Never(CONTROLLER), "update_start os_update director_stop"),
    ("ovrc", Never(WHOLE), "cloud_backup_restore"),
    ("ovrc", Never("it changed the plan of the customer"), "plan_new plan_four"),
    ("ovrc", Acts, "update_stop os_stop"),
    ("ovrc", Here, "sign_in sign_in_code sign_in_paste sign_out dealer_code terms_accept password_change password_new takeover_use takeover_forget"),
];

/// What Undo can say about an op that writes. `None`: nobody wrote it down yet.
pub fn way(area: &str, op: &str) -> Option<Way> {
    TABLE.iter().find(|(a, _, ops)| *a == area && ops.split(' ').any(|o| o == op)).map(|r| r.1)
}
/// Every op in the table: area, op.
pub fn ways() -> impl Iterator<Item = (&'static str, &'static str)> {
    TABLE.iter().flat_map(|(a, _, ops)| ops.split(' ').map(move |o| (*a, o)))
}

/// Everything these change goes over the connection of the program, in the task of the op, so its calls can be counted.
const COUNTED: [&str; 7] = ["system", "connections", "programming", "agents", "navigator", "media", "find"];

/// Why a change that worked cannot be taken back. `None`: it can be, or nothing was changed. `sent`: how many calls that
/// change something went out.
fn no_way_back(area: &str, op: &str, answer: &Value, sent: u64) -> Option<String> {
    if answer["undo"].as_array().is_some_and(|u| !u.is_empty()) {
        return None;
    }
    let way = way(area, op);
    if matches!(way, Some(Acts | Here)) {
        return None;
    }
    // It says itself that all is as it was, that it only looked, that a no was the answer, or that it only moved a device.
    let is = |k: &str, v: bool| answer.get(k) == Some(&json!(v));
    if ["unchanged", "dry_run", "practice", "live"].iter().any(|k| is(k, true)) || is("changed", false) || is("sent", false) {
        return None;
    }
    // A plan is kept on this computer: an empty way back is the answer when it is as it was.
    if area == "plan" && answer["undo"].is_array() {
        return None;
    }
    // A question can change something too: a room makes a menu when it is asked for it. The op says so then.
    let says_so = is("changed", true) || is("unchanged", false) && answer["no_undo"].is_string();
    if sent == 0 && !says_so && COUNTED.contains(&area) {
        return None;
    }
    Some(match (answer["no_undo"].as_str(), way) {
        (Some(own), _) => own.to_string(),
        (None, Some(Never(why))) => why.to_string(),
        _ => "the program could not note how it was before".to_string(),
    })
}

/// The way back asks for just what was asked for now: it was so already. Only for an op that sets something to a value; one
/// that swaps or moves can have itself as its way back.
fn was_so(area: &str, op: &str, args: &Value, answer: &Value) -> bool {
    let [back] = answer["undo"].as_array().map_or(&[][..], |u| u) else { return false };
    let sets = ["set", "rename", "save", "switch", "order"].iter().any(|w| op.split('_').any(|p| p == *w));
    let same = |b: &serde_json::Map<String, Value>| !b.is_empty() && b.iter().all(|(k, v)| args.get(k) == Some(v));
    sets && back["op"] == op && back["area"].as_str().is_none_or(|a| a == area) && back["args"].as_object().is_some_and(same)
        // What was given and is not in the way back can be what changed.
        && args.as_object().is_some_and(|a| a.keys().all(|k| back["args"].get(k).is_some()))
}

/// Runs the work of an op. The answer to a change that cannot be taken back says so in `no_undo`, in plain words.
/// The same value once more changes nothing, and is no step either.
pub async fn noted(area: &'static str, info: OpInfo, args: &Value, work: OpFuture) -> AreaResult {
    if !info.write {
        return work.await;
    }
    let (done, sent) = c4_core::guard::count_sent(work).await;
    let mut v = done?;
    if was_so(area, info.name, args, &v) {
        (v["undo"], v["unchanged"]) = (json!([]), json!(true));
    }
    match no_way_back(area, info.name, &v, sent) {
        Some(why) if v.is_object() => v["no_undo"] = json!(why),
        _ => if let Some(o) = v.as_object_mut() { o.remove("no_undo"); },
    }
    Ok(v)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_op_stands_there_once() {
        let mut all: Vec<_> = ways().collect();
        let n = all.len();
        all.sort();
        all.dedup();
        assert_eq!(all.len(), n, "an op stands there twice");
    }
    #[test]
    fn the_same_value_once_more_is_no_change() {
        let so = |op: &str, args: Value, back: Value| was_so("agents", op, &args, &json!({ "undo": [{ "op": op, "args": back }] }));
        assert!(so("scene_rename", json!({ "scene_id": 1, "name": "Movie" }), json!({ "scene_id": 1, "name": "Movie" })));
        assert!(!so("scene_rename", json!({ "scene_id": 1, "name": "Cinema" }), json!({ "scene_id": 1, "name": "Movie" })));
        // It does not say what one of the values was.
        assert!(!so("message_save", json!({ "id": 1, "name": "Leak", "text": "New" }), json!({ "id": 1, "name": "Leak" })));
        // Its own way back.
        assert!(!so("swap", json!({ "from": 1, "to": 2 }), json!({ "from": 1, "to": 2 })));
    }
    #[test]
    fn a_change_says_why_it_cannot_be_taken_back() {
        let no = |area: &str, op: &str, v: Value, sent| no_way_back(area, op, &v, sent);
        let undo = json!({ "undo": [{ "op": "rename", "args": {} }] });
        assert_eq!(no("system", "rename", undo.clone(), 1), None);
        // An empty way back after a change is none.
        assert!(no("system", "set_property", json!({ "undo": [] }), 1).is_some());
        assert!(no("agents", "user_password", json!({}), 1).unwrap().contains("password"));
        assert_eq!(no("agents", "user_password", json!({ "no_undo": "It was the first one." }), 1).as_deref(), Some("It was the first one."));
        // An op that nobody wrote down is never silent.
        assert!(no("agents", "something_new", json!({}), 1).is_some());
        // Nothing was changed: nothing was sent, or it says so.
        assert_eq!((no("system", "set_property", json!({ "undo": [] }), 0), no("system", "set_many", json!({ "unchanged": true }), 2)), (None, None));
        // A room makes a menu when it is asked for it, and a question is not counted.
        assert!(no("navigator", "menu_apply", json!({ "unchanged": false, "undo": [], "no_undo": "It has one now." }), 0).is_some());
        assert!(no("navigator", "menu_make", json!({ "changed": true }), 0).is_some());
        assert_eq!(no("agents", "variable_set", json!({ "unchanged": true, "no_undo": "It stays." }), 0), None);
        // What another task or another way of talking did is not counted, so there it means nothing.
        assert!(no("tools", "project_clear", json!({}), 0).is_some());
        assert_eq!((no("agents", "scene_run", json!({}), 1), no("drivers", "pin", json!({}), 0)), (None, None));
    }
}
