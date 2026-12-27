# Touch input

`rfiles` accepts the primary contact from Wayland `wl_touch`. Tapping activates
the same controls as a primary mouse click, including the sidebar, theme
settings, menus, toolbar and file rows. Sliding vertically from the file-list
rows scrolls the list, and sliding inside the Settings modal scrolls its
options; a predominantly horizontal movement from a selected row can start
the existing drag-and-drop flow. Moving a touch outside the
window may start an external Wayland drag. The active touch is cancelled if
the compositor cancels the sequence, the seat loses touch capability, or the
window is resized.

Holding a stationary finger for 600 ms opens the same context menu as a
right-click, without waiting for finger release. The pending tap is only
activated on release, so long-pressing does not also open a folder or trigger
another button. Scrolling or dragging cancels the long-press timer. The
event loop sleeps while waiting; it does not poll continuously.

Touches on the native root, independent child surfaces and the hybrid panel
and overlay surfaces are translated into window coordinates before hit
testing. The first active finger owns the gesture; extra simultaneous fingers
are ignored. There are no pinch, kinetic-scroll or multitouch gestures
in this phase. Other toolkit clients using `App::run`
receive primary-contact taps as clicks.

This requires a Wayland seat advertising `wl_seat.capability.touch`. A
compositor that only emulates pointer input from touch continues to work
through the existing pointer path.
