package com.run.rmp

import android.content.ComponentName
import android.content.Context
import android.content.Intent
import android.content.ServiceConnection
import android.os.Bundle
import android.os.IBinder
import androidx.activity.ComponentActivity
import androidx.activity.compose.setContent
import androidx.activity.enableEdgeToEdge
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import com.run.rmp.playback.PlaybackRuntime
import com.run.rmp.playback.PlaybackService
import com.run.rmp.ui.LocalDownloads
import com.run.rmp.ui.RmpApp

class MainActivity : ComponentActivity() {
    private var playback by mutableStateOf<PlaybackRuntime?>(null)
    private var bound = false
    private val store
        get() = (application as RmpApplication).store

    private val connection =
        object : ServiceConnection {
            override fun onServiceConnected(name: ComponentName?, service: IBinder?) {
                playback = (service as PlaybackService.LocalBinder).playback
                if (BuildConfig.DEBUG && intent.getBooleanExtra("RMP_MUTED", false))
                    playback?.mute(true)
            }

            override fun onServiceDisconnected(name: ComponentName?) {
                playback = null
            }
        }

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        enableEdgeToEdge()
        if (BuildConfig.DEBUG) intent.getStringExtra("RMP_SERVER")?.let(store::connect)
        bound =
            bindService(
                Intent(this, PlaybackService::class.java).setAction(PlaybackService.LOCAL_BIND),
                connection,
                Context.BIND_AUTO_CREATE,
            )
        setContent {
            val downloads by store.downloads.state.collectAsStateWithLifecycle()
            CompositionLocalProvider(LocalDownloads provides downloads) {
                RmpApp(store, playback)
            }
        }
    }

    override fun onStart() {
        super.onStart()
        store.foreground(true)
    }

    override fun onStop() {
        store.foreground(false)
        playback?.video?.hide()
        super.onStop()
    }

    override fun onDestroy() {
        if (bound) unbindService(connection)
        super.onDestroy()
    }
}
