package app.gstream.android;

import android.app.Service;
import android.content.Intent;
import android.content.pm.ServiceInfo;
import android.os.Build;
import android.os.IBinder;

/**
 * Keeps the app going while music plays, with the notification of {@link NowPlaying}. It plays
 * nothing itself: libmpv does, in this process.
 */
public final class MediaService extends Service {
    @Override
    public int onStartCommand(Intent intent, int flags, int startId) {
        NowPlaying now = NowPlaying.current;
        if (now == null) {
            // Restarted without the app: there is nothing to show.
            stopSelf();
            return START_NOT_STICKY;
        }
        if (Build.VERSION.SDK_INT >= 29) {
            startForeground(NowPlaying.NOTIFICATION, now.notification(),
                    ServiceInfo.FOREGROUND_SERVICE_TYPE_MEDIA_PLAYBACK);
        } else {
            startForeground(NowPlaying.NOTIFICATION, now.notification());
        }
        if (intent != null && intent.hasExtra("what")) {
            now.button(intent.getIntExtra("what", NowPlaying.PAUSE));
        }
        return START_NOT_STICKY;
    }

    /** Swiped away from the recent apps: over, as the notification would otherwise stay. */
    @Override
    public void onTaskRemoved(Intent rootIntent) {
        if (NowPlaying.current != null) {
            NowPlaying.current.button(NowPlaying.STOP);
        }
        stopSelf();
    }

    @Override
    public IBinder onBind(Intent intent) {
        return null;
    }
}
