# dmgbuild settings for the release disk image: the app beside an
# Applications link, on a background that says to drag one onto the other.
# dmgbuild writes the Finder layout (.DS_Store) itself, without driving
# Finder. scripts/dmg.sh passes the paths as -D defines.
app = defines["app"]  # noqa: F821 (dmgbuild provides defines)
here = defines["here"]  # noqa: F821

format = "UDZO"
files = [app]
symlinks = {"Applications": "/Applications"}
icon = here + "/../Oxidive.icns"
background = here + "/background.tiff"

window_rect = ((200, 120), (660, 448))
default_view = "icon-view"
show_status_bar = False
show_tab_view = False
show_toolbar = False
show_pathbar = False
show_sidebar = False
icon_size = 112
text_size = 13
icon_locations = {
    "Oxidive.app": (180, 232),
    "Applications": (480, 232),
    # Out of sight even when Finder is set to show hidden files.
    ".background.tiff": (900, 120),
    ".VolumeIcon.icns": (900, 240),
    ".DS_Store": (900, 360),
    ".fseventsd": (1020, 120),
    ".Trashes": (1020, 240),
}
hide_extensions = ["Oxidive.app"]
hide = [".background.tiff", ".VolumeIcon.icns"]
