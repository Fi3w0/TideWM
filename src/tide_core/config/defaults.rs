pub(super) const DEFAULT_EBB_WAVE: &str = include_str!("../../../share/defaults/ebb.wave");

pub(super) const DEFAULT_CONFIG_WAVE: &str = r#"# TideWM config. Saving this file applies it right away.
# This file only holds what people usually change; everything else has a
# default. Every setting, action and default is in the docs:
# https://github.com/Fi3w0/TideWM/blob/master/DOCUMENTATION.md
#
# Lines starting with # are notes. Remove the # in front of a line to use it.
# Broke your keys? Ctrl+Alt+Escape turns on a safe set (terminal, close,
# quit) until the next reload.

include "keybinds.wave"         # your keybinds
include "ebb.wave"              # Ebb: memory and cache cleanup

@mod = SUPER                    # the key every bind uses; ALT works too
drag_modifier = mod             # hold it: left-drag moves a window, right-drag resizes

# The hint card on an empty desktop. Set false to stop showing it.
welcome_hint = true

# Terminal for $mod+Return. Left out, TideWM uses the first one installed.
# terminal = foot

# ~~~~~~~~~~~~~~~~~ layout ~~~~~~~~~~~~~~~~~

# engine: classic (workspaces), scroll (columns) or ocean (one endless
# canvas). Switch live here or with `tidectl engine scroll`.
# engine = scroll
# layout = master               # classic: bsp, master, cascade or floating
# gaps = 12                     # space around windows, in pixels

# ~~~~~~~~~~~~~~~~~ look ~~~~~~~~~~~~~~~~~

# All water effects (ripples, glass, wave transitions) at once. Each one
# also has its own block in the docs: animations, border, shadow, frost...
# water_effects = false

# ~~~~~~~~~~~~~~~~~ input ~~~~~~~~~~~~~~~~~

input {
    # xkb_layout = us,de        # keyboard layouts
    # xkb_options = grp:alt_shift_toggle

    touchpad {
        # Tap to click and disable while typing are already on.
        # natural_scroll = true
    }
}

# ~~~~~~~~~~~~~~~~~ monitors ~~~~~~~~~~~~~~~~~

# Mode, scale and position are set automatically. `tidectl outputs` lists
# your monitors; add a block only to change one.
# output eDP-1 {
#     mode = 1920x1080@60
#     scale = 1.25
#     position = 0x0
# }

# ~~~~~~~~~~~~~~~~~ startup and environment ~~~~~~~~~~~~~~~~~

# Programs to start with TideWM: a bar, a wallpaper, notifications.
# spawn = [waybar, "swaybg -i ~/wallpaper.png"]

# Variables for apps TideWM starts. The cursor theme and size already
# follow your GTK or KDE settings.
# env {
#     XCURSOR_THEME = Adwaita
# }

# ~~~~~~~~~~~~~~~~~ window rules ~~~~~~~~~~~~~~~~~

# Float, size or place apps by app_id or title (regex works).
# `tidectl windows` shows the app_id of open windows.
# rule {
#     app_id = pavucontrol
#     float = true
# }
"#;

/// The keybind half of the shipped default, `include`d by
/// `DEFAULT_CONFIG_WAVE` -- a real split (not just an example in a
/// comment) so a fresh install looks like the two-file layout this
/// project's own docs already recommend. Mirrors `RawConfig::default()`'s
/// hardcoded fallback bind-for-bind (see the `default_layout_keybinds_...`
/// and `default_mode_...` tests below, which assert both agree) --
/// `RawConfig::default()` is the ultimate hard fallback used when no
/// config exists at all or parsing fails outright, so the two must never
/// silently diverge.
pub(super) const DEFAULT_KEYBINDS_WAVE: &str = r#"# Keybinds. bind <keys> { <action> }. $mod is set in config.wave.
# Every action: https://github.com/Fi3w0/TideWM/blob/master/DOCUMENTATION.md#action-strings

# ~~~~~~~~~~~~~~~~~ apps ~~~~~~~~~~~~~~~~~

# Each program bind runs the first tool of its list that is installed. With
# none installed the bind does nothing. Put your own command in to change it.
# spawn-terminal opens `terminal` from config.wave, or the first one installed.
bind $mod+Return  { spawn-terminal }
# Quoted here because a bare `--` starts a comment.
bind $mod+D  { "spawn:" .. wave("fuzzel", "wofi --show drun", "rofi -show drun", "tofi-drun --drun-launch=true", "bemenu-run", "wmenu-run") }
# bind $mod+E  { spawn:thunar }

# ~~~~~~~~~~~~~~~~~ windows ~~~~~~~~~~~~~~~~~

bind $mod+Q  { close-window }
bind $mod+Shift+Q  { quit }

bind $mod+V  { toggle-floating }
bind $mod+F  { toggle-fullscreen }
bind $mod+M  { toggle-border-fullscreen }
bind $mod+Shift+M  { resize-to-monitor }
bind $mod+P  { toggle-pin }
bind $mod+Shift+P  { toggle-pseudo-tile }

# Focus and swap, vim-style
bind $mod+H  { focus-left }
bind $mod+L  { focus-right }
bind $mod+K  { focus-up }
bind $mod+J  { focus-down }
bind $mod+Shift+H  { swap-left }
bind $mod+Shift+L  { swap-right }
bind $mod+Shift+K  { swap-up }
bind $mod+Shift+J  { swap-down }
bind $mod+Tab  { cycle-focus }

# ~~~~~~~~~~~~~~~~~ tiling ~~~~~~~~~~~~~~~~~

bind $mod+W  { layout:bsp }
bind $mod+Shift+W  { layout:master }
bind $mod+Ctrl+Minus  { master-shrink }
bind $mod+Ctrl+Equal  { master-grow }
bind $mod+O  { toggle-overview }

# Group windows into one tabbed slot
bind $mod+Ctrl+H  { group-left }
bind $mod+Ctrl+L  { group-right }
bind $mod+Ctrl+K  { group-up }
bind $mod+Ctrl+J  { group-down }
bind $mod+Shift+G  { ungroup }
bind $mod+BracketRight  { cycle-tab-next }
bind $mod+BracketLeft  { cycle-tab-prev }

bind $mod+Minus  { toggle-scratchpad }
bind $mod+Shift+Minus  { move-to-scratchpad }

# ~~~~~~~~~~~~~~~~~ workspaces ~~~~~~~~~~~~~~~~~

bind $mod+1  { workspace:1 }
bind $mod+2  { workspace:2 }
bind $mod+3  { workspace:3 }
bind $mod+4  { workspace:4 }
bind $mod+5  { workspace:5 }
bind $mod+6  { workspace:6 }
bind $mod+7  { workspace:7 }
bind $mod+8  { workspace:8 }
bind $mod+9  { workspace:9 }
bind $mod+0  { workspace:10 }
bind $mod+Shift+1  { move-to-workspace:1 }
bind $mod+Shift+2  { move-to-workspace:2 }
bind $mod+Shift+3  { move-to-workspace:3 }
bind $mod+Shift+4  { move-to-workspace:4 }
bind $mod+Shift+5  { move-to-workspace:5 }
bind $mod+Shift+6  { move-to-workspace:6 }
bind $mod+Shift+7  { move-to-workspace:7 }
bind $mod+Shift+8  { move-to-workspace:8 }
bind $mod+Shift+9  { move-to-workspace:9 }
bind $mod+Shift+0  { move-to-workspace:10 }

# ~~~~~~~~~~~~~~~~~ modes ~~~~~~~~~~~~~~~~~

# A mode (like sway/Hyprland's): a temporary keybind layer, entered
# below, left active until its own exit -- not tied to focus.
bind $mod+N  { mode:nav }
mode nav {
    bind h  { focus-left }
    bind l { focus-right }
    bind k { focus-up }
    bind j { focus-down }
    bind Escape { exit-mode }
}

# ~~~~~~~~~~~~~~~~~ ocean's camera ~~~~~~~~~~~~~~~~~

# These only do anything with engine = ocean. They use $mod+Alt so they
# never take a chord an app or another bind uses. With the mouse, $mod+drag
# pans the canvas and $mod+wheel zooms; on a touchpad, 3-finger swipe and
# two-finger scroll pan and pinch zooms (see `ocean { }` in the docs).
bind $mod+Alt+Left  { ocean-pan-left }
bind $mod+Alt+Right  { ocean-pan-right }
bind $mod+Alt+Up  { ocean-pan-up }
bind $mod+Alt+Down  { ocean-pan-down }
bind $mod+Alt+Equal  { ocean-zoom-in }
bind $mod+Alt+plus  { ocean-zoom-in }
bind $mod+Alt+KP_Add  { ocean-zoom-in }
bind $mod+Alt+Minus  { ocean-zoom-out }
bind $mod+Alt+KP_Subtract  { ocean-zoom-out }
bind $mod+Alt+0  { ocean-zoom-reset }
bind $mod+Alt+A  { ocean-fit-all }
bind $mod+Alt+F  { ocean-frame-window }
bind $mod+Alt+C  { ocean-center-focused }
# bind $mod+Ctrl+D  { sink-window }
# bind $mod+Ctrl+Shift+D  { ocean-dredge-window }
# bind $mod+Ctrl+Shift+U  { ocean-surface-window }

# ~~~~~~~~~~~~~~~~~ media keys and screenshots ~~~~~~~~~~~~~~~~~

bind XF86AudioRaiseVolume  { spawn:$wave(wpctl set-volume -l 1 @DEFAULT_AUDIO_SINK@ 5%+, pactl set-sink-volume @DEFAULT_SINK@ +5%) }
bind XF86AudioLowerVolume  { spawn:$wave(wpctl set-volume @DEFAULT_AUDIO_SINK@ 5%-, pactl set-sink-volume @DEFAULT_SINK@ -5%) }
bind XF86AudioMute  { spawn:$wave(wpctl set-mute @DEFAULT_AUDIO_SINK@ toggle, pactl set-sink-mute @DEFAULT_SINK@ toggle) }
bind XF86MonBrightnessUp  { spawn:$wave(brightnessctl set 5%+) }
bind XF86MonBrightnessDown  { spawn:$wave(brightnessctl set 5%-) }

# Print saves the whole screen to your Pictures folder (grim). Shift+Print
# copies a selected area to the clipboard (grim, slurp and wl-copy).
bind Print  { spawn:$wave(grim) }
bind Shift+Print  { "spawn:sh -c 'grim -g \"$(slurp)\" - | wl-copy'" }
"#;
