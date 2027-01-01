package app.gstream.android;

import android.app.Notification;
import android.app.NotificationChannel;
import android.app.NotificationManager;
import android.app.PendingIntent;
import android.content.BroadcastReceiver;
import android.content.Context;
import android.content.Intent;
import android.content.IntentFilter;
import android.graphics.Bitmap;
import android.graphics.BitmapFactory;
import android.media.AudioAttributes;
import android.media.AudioFocusRequest;
import android.media.AudioManager;
import android.media.MediaMetadata;
import android.media.session.MediaSession;
import android.media.session.PlaybackState;
import android.os.Build;
import android.os.PowerManager;

/**
 * What plays, as Android knows it: the media session behind the lock screen, the notification and
 * the buttons of headsets, and the audio focus. The app says what plays; what the system or a
 * button asks for goes back to it. Only used on the UI thread. Music also gets a foreground
 * service ({@link MediaService}), so that it goes on with the app out of sight.
 */
final class NowPlaying {
    static final int PLAY = 0;
    static final int PAUSE = 1;
    static final int NEXT = 2;
    static final int PREVIOUS = 3;
    static final int STOP = 4;
    static final int SEEK = 5;
    static final int NOTIFICATION = 1;
    private static final String CHANNEL = "playback";

    /** The one of the running app, for the service. */
    static NowPlaying current;

    private final Context context;
    private final MediaSession session;
    private final AudioManager audio;
    private final AudioFocusRequest focus;
    private final PowerManager.WakeLock awake;

    private String item = "";
    private String title = "";
    private String artist = "";
    private String album = "";
    private long duration;
    private long position;
    private boolean playing;
    private boolean music;
    private Bitmap art;
    private boolean focused;
    /** Paused by another app for a moment, to go on by itself afterwards. */
    private boolean resume;
    private boolean noisyHeard;

    private final BroadcastReceiver noisy = new BroadcastReceiver() {
        @Override
        public void onReceive(Context c, Intent intent) {
            send(PAUSE, 0);
        }
    };

    NowPlaying(Context context) {
        this.context = context.getApplicationContext();
        audio = context.getSystemService(AudioManager.class);
        focus = new AudioFocusRequest.Builder(AudioManager.AUDIOFOCUS_GAIN)
                .setAudioAttributes(new AudioAttributes.Builder()
                        .setUsage(AudioAttributes.USAGE_MEDIA)
                        .setContentType(AudioAttributes.CONTENT_TYPE_MUSIC)
                        .build())
                .setOnAudioFocusChangeListener(this::onFocus)
                .build();
        awake = context.getSystemService(PowerManager.class)
                .newWakeLock(PowerManager.PARTIAL_WAKE_LOCK, "gstream:music");
        awake.setReferenceCounted(false);
        session = new MediaSession(context, "GStream");
        session.setCallback(new MediaSession.Callback() {
            @Override
            public void onPlay() {
                send(PLAY, 0);
            }

            @Override
            public void onPause() {
                resume = false;
                send(PAUSE, 0);
            }

            @Override
            public void onSkipToNext() {
                send(NEXT, 0);
            }

            @Override
            public void onSkipToPrevious() {
                send(PREVIOUS, 0);
            }

            @Override
            public void onStop() {
                send(STOP, 0);
            }

            @Override
            public void onSeekTo(long to) {
                send(SEEK, to);
            }
        });
        Intent open = new Intent(context, MainActivity.class);
        session.setSessionActivity(
                PendingIntent.getActivity(context, 0, open, PendingIntent.FLAG_IMMUTABLE));
        NotificationChannel channel = new NotificationChannel(CHANNEL, "Playback",
                NotificationManager.IMPORTANCE_LOW);
        channel.setShowBadge(false);
        context.getSystemService(NotificationManager.class).createNotificationChannel(channel);
        current = this;
    }

    private static void send(int what, long position) {
        MainActivity.onMedia(what, position);
    }

    void show(String item, String title, String artist, String album, long duration, boolean music) {
        if (!item.equals(this.item)) {
            art = null;
            this.item = item;
        }
        this.title = title;
        this.artist = artist;
        this.album = album;
        this.duration = duration;
        this.music = music;
        metadata();
    }

    /** The cover of {@code item}, as the picture file it came in. */
    void art(String item, byte[] picture) {
        if (!item.equals(this.item)) {
            return;
        }
        art = BitmapFactory.decodeByteArray(picture, 0, picture.length);
        metadata();
        refresh();
    }

    void state(boolean playing, long position) {
        this.playing = playing;
        this.position = position;
        int state = playing ? PlaybackState.STATE_PLAYING : PlaybackState.STATE_PAUSED;
        session.setPlaybackState(new PlaybackState.Builder()
                .setActions(PlaybackState.ACTION_PLAY | PlaybackState.ACTION_PAUSE
                        | PlaybackState.ACTION_PLAY_PAUSE | PlaybackState.ACTION_SKIP_TO_NEXT
                        | PlaybackState.ACTION_SKIP_TO_PREVIOUS | PlaybackState.ACTION_SEEK_TO
                        | PlaybackState.ACTION_STOP)
                .setState(state, position, playing ? 1f : 0f)
                .build());
        session.setActive(true);
        if (playing) {
            takeFocus();
            listenForUnplugging(true);
        } else {
            listenForUnplugging(false);
        }
        if (music) {
            if (playing) {
                awake.acquire();
            } else {
                awake.release();
            }
            try {
                context.startForegroundService(new Intent(context, MediaService.class));
            } catch (IllegalStateException e) {
                // Android 12 refuses it from out of sight: the music plays on without it.
                android.util.Log.w("GStream", "no playback service from the background", e);
            }
        } else {
            context.stopService(new Intent(context, MediaService.class));
        }
    }

    void stop() {
        playing = false;
        resume = false;
        item = "";
        art = null;
        session.setPlaybackState(new PlaybackState.Builder()
                .setState(PlaybackState.STATE_STOPPED, 0, 0f)
                .build());
        session.setActive(false);
        awake.release();
        listenForUnplugging(false);
        if (focused) {
            audio.abandonAudioFocusRequest(focus);
            focused = false;
        }
        context.stopService(new Intent(context, MediaService.class));
    }

    private void metadata() {
        MediaMetadata.Builder m = new MediaMetadata.Builder()
                .putString(MediaMetadata.METADATA_KEY_TITLE, title)
                .putString(MediaMetadata.METADATA_KEY_ARTIST, artist)
                .putString(MediaMetadata.METADATA_KEY_ALBUM, album)
                .putLong(MediaMetadata.METADATA_KEY_DURATION, duration);
        if (art != null) {
            m.putBitmap(MediaMetadata.METADATA_KEY_ALBUM_ART, art);
        }
        session.setMetadata(m.build());
    }

    private void refresh() {
        if (music && !item.isEmpty()) {
            context.getSystemService(NotificationManager.class)
                    .notify(NOTIFICATION, notification());
        }
    }

    Notification notification() {
        Notification.Builder n = new Notification.Builder(context, CHANNEL)
                .setSmallIcon(android.R.drawable.ic_media_play)
                .setContentTitle(title)
                .setContentText(artist)
                .setLargeIcon(art)
                .setContentIntent(session.getController().getSessionActivity())
                .setOnlyAlertOnce(true)
                .setShowWhen(false)
                .setOngoing(playing)
                .setVisibility(Notification.VISIBILITY_PUBLIC);
        // Android 13 draws the buttons from the session; older ones need them here.
        n.addAction(button(android.R.drawable.ic_media_previous, "Previous", PREVIOUS));
        n.addAction(playing
                ? button(android.R.drawable.ic_media_pause, "Pause", PAUSE)
                : button(android.R.drawable.ic_media_play, "Play", PLAY));
        n.addAction(button(android.R.drawable.ic_media_next, "Next", NEXT));
        n.setStyle(new Notification.MediaStyle()
                .setMediaSession(session.getSessionToken())
                .setShowActionsInCompactView(0, 1, 2));
        return n.build();
    }

    private Notification.Action button(int icon, String label, int what) {
        Intent intent = new Intent(context, MediaService.class).putExtra("what", what);
        PendingIntent pending = PendingIntent.getForegroundService(context, what, intent,
                PendingIntent.FLAG_IMMUTABLE | PendingIntent.FLAG_UPDATE_CURRENT);
        return new Notification.Action.Builder(
                android.graphics.drawable.Icon.createWithResource(context, icon), label, pending)
                .build();
    }

    /** A button of the notification, before Android 13. */
    void button(int what) {
        send(what, 0);
    }

    private void takeFocus() {
        if (!focused) {
            focused = audio.requestAudioFocus(focus) == AudioManager.AUDIOFOCUS_REQUEST_GRANTED;
        }
    }

    private void onFocus(int change) {
        if (change == AudioManager.AUDIOFOCUS_LOSS) {
            resume = false;
            focused = false;
            send(PAUSE, 0);
        } else if (change == AudioManager.AUDIOFOCUS_LOSS_TRANSIENT) {
            resume = playing;
            send(PAUSE, 0);
        } else if (change == AudioManager.AUDIOFOCUS_GAIN && resume) {
            resume = false;
            send(PLAY, 0);
        }
    }

    private void listenForUnplugging(boolean on) {
        if (on == noisyHeard) {
            return;
        }
        noisyHeard = on;
        if (!on) {
            context.unregisterReceiver(noisy);
            return;
        }
        IntentFilter filter = new IntentFilter(AudioManager.ACTION_AUDIO_BECOMING_NOISY);
        if (Build.VERSION.SDK_INT >= 33) {
            context.registerReceiver(noisy, filter, Context.RECEIVER_NOT_EXPORTED);
        } else {
            context.registerReceiver(noisy, filter);
        }
    }
}
