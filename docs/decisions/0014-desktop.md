# 0014 Taskbar menu, controllers, notifications

**Taskbar menu:** entries start `GStream.exe` with a word or `--open=ID`. A second process hands that to the first through a named
pipe (local, same user, inbound only, 64 bytes, six known forms) and ends. Titles stay out while a PIN is set or titles are hidden from
Windows. Removed with "Delete everything" and by the uninstaller's clean-up.

**Controllers:** Windows.Gaming.Input, which is part of Windows. It doesn't report presses, so a thread reads 60 times a second, but
only while a controller is connected and GStream is in front; otherwise it sleeps on a condition variable. Presses become the keys
GStream knows. DualShock 4 and DualSense are read by the button order of their USB reports.

**Notifications:** WinRT toasts, off by default. They need a name in `HKCU\Software\Classes\AppUserModelId`, written with the first
one and removed with everything else. No background service, no schedule: Seerr is asked every 15 minutes while GStream runs, new
titles follow the server's own event.
