package com.imu.reader.video

import android.app.Activity
import android.graphics.Color
import android.os.Handler
import android.os.Looper
import android.view.ViewGroup
import android.webkit.JavascriptInterface
import android.webkit.WebView
import androidx.media3.common.C
import androidx.media3.common.MediaItem
import androidx.media3.common.PlaybackException
import androidx.media3.common.Player
import androidx.media3.common.TrackSelectionOverride
import androidx.media3.common.Tracks
import androidx.media3.common.text.CueGroup
import androidx.media3.exoplayer.DefaultRenderersFactory
import androidx.media3.exoplayer.ExoPlayer
import androidx.media3.ui.AspectRatioFrameLayout
import androidx.media3.ui.PlayerView
import org.json.JSONArray
import org.json.JSONObject

/**
 * Video on Android: Media3 plays behind the WebView (made transparent while it does), and Imu's own
 * Svelte controls stay on top. The WebView's <video> element is driven through this bridge
 * (app/src/lib/native-video.js), so Player.svelte works unchanged. Media3 uses the phone's own
 * decoders: Dolby (E-AC3 / Atmos) where the hardware has it, every audio track (dubs), and text
 * subtitle tracks inside the file, whose cues go back to the page to be drawn like addon ones.
 */
class NativeVideo(private val activity: Activity, private val web: WebView) {
  private val main = Handler(Looper.getMainLooper())
  private var player: ExoPlayer? = null
  private var view: PlayerView? = null
  private var gen = 0 // bumps on every load, so the page can tell one stream's state from the next
  private var error: String? = null
  private var cue = ""
  @Volatile private var snapshot = "{}"

  private val listener = object : Player.Listener {
    override fun onPlayerError(e: PlaybackException) { error = e.errorCodeName; snap() }
    override fun onCues(g: CueGroup) { cue = g.cues.mapNotNull { it.text?.toString() }.joinToString("\n"); snap() }
    override fun onEvents(p: Player, events: Player.Events) = snap()
  }

  private val ticker = object : Runnable {
    override fun run() {
      if (player == null) return
      snap()
      main.postDelayed(this, 200)
    }
  }

  private fun ui(f: () -> Unit) = main.post(f)

  private fun ensure(): ExoPlayer = player ?: run {
    // Hardware decoders first; the platform's software ones only as a fallback.
    val renderers = DefaultRenderersFactory(activity).setEnableDecoderFallback(true)
    val p = ExoPlayer.Builder(activity, renderers).build()
    p.addListener(listener)
    val v = PlayerView(activity).apply {
      useController = false
      subtitleView?.visibility = android.view.View.GONE // the page draws subtitles
      resizeMode = AspectRatioFrameLayout.RESIZE_MODE_FIT
      setShutterBackgroundColor(Color.BLACK)
      setBackgroundColor(Color.BLACK)
      player = p
    }
    // Behind the WebView, in the same parent.
    (web.parent as ViewGroup).addView(v, 0, ViewGroup.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.MATCH_PARENT))
    web.setBackgroundColor(Color.TRANSPARENT)
    player = p
    view = v
    main.post(ticker)
    p
  }

  private fun tracks(type: Int): List<Pair<Tracks.Group, Int>> {
    val p = player ?: return emptyList()
    return p.currentTracks.groups.filter { it.type == type }.flatMap { g -> (0 until g.length).filter { g.isTrackSupported(it) }.map { g to it } }
  }

  private fun snap() {
    val p = player ?: return
    val o = JSONObject()
    o.put("gen", gen)
    o.put("pos", p.currentPosition / 1000.0)
    o.put("dur", if (p.duration == C.TIME_UNSET) 0.0 else p.duration / 1000.0)
    o.put("buffered", p.bufferedPosition / 1000.0)
    o.put("playing", p.playWhenReady)
    o.put("state", when (p.playbackState) { Player.STATE_BUFFERING -> "buffering"; Player.STATE_READY -> "ready"; Player.STATE_ENDED -> "ended"; else -> "idle" })
    o.put("w", p.videoSize.width)
    o.put("h", p.videoSize.height)
    o.put("error", error ?: JSONObject.NULL)
    o.put("cue", cue)
    for ((key, type) in listOf("audio" to C.TRACK_TYPE_AUDIO, "text" to C.TRACK_TYPE_TEXT)) {
      o.put(key, JSONArray(tracks(type).map { (g, i) ->
        val f = g.getTrackFormat(i)
        JSONObject().put("label", f.label ?: "").put("lang", f.language ?: "").put("codec", f.sampleMimeType ?: "")
          .put("text", type != C.TRACK_TYPE_TEXT || f.sampleMimeType?.let { "pgs" !in it && "dvb" !in it && "vobsub" !in it } == true)
          .put("sel", g.isTrackSelected(i))
      }))
    }
    snapshot = o.toString()
  }

  private fun select(type: Int, i: Int) {
    val p = player ?: return
    val list = tracks(type)
    val b = p.trackSelectionParameters.buildUpon()
    if (i < 0 || i >= list.size) b.setTrackTypeDisabled(type, true)
    else {
      val (g, t) = list[i]
      b.setTrackTypeDisabled(type, false).setOverrideForType(TrackSelectionOverride(g.mediaTrackGroup, t))
    }
    p.trackSelectionParameters = b.build()
  }

  // ---- the page's side (any thread; Media3 runs on the main one) ----

  @JavascriptInterface fun state(): String = snapshot

  /** Starts a stream; audioLang: the preferred dub ("" = the file's default). */
  @JavascriptInterface fun load(url: String, audioLang: String) = ui {
    val p = ensure()
    gen++
    error = null
    cue = ""
    p.trackSelectionParameters = p.trackSelectionParameters.buildUpon()
      .clearOverrides()
      .setPreferredAudioLanguage(audioLang.ifEmpty { null })
      .setTrackTypeDisabled(C.TRACK_TYPE_TEXT, true) // until a subtitle track is picked
      .build()
    p.setMediaItem(MediaItem.fromUri(url))
    p.prepare()
    p.playWhenReady = true
    snap()
  }

  @JavascriptInterface fun play() = ui { player?.play() }
  @JavascriptInterface fun pause() = ui { player?.pause() }
  @JavascriptInterface fun seek(sec: Double) = ui { player?.seekTo((sec * 1000).toLong()) }
  @JavascriptInterface fun rate(r: Double) = ui { player?.setPlaybackSpeed(r.toFloat()) }
  @JavascriptInterface fun volume(v: Double) = ui { player?.volume = v.toFloat() }
  /** i: index among the stream's playable audio tracks. */
  @JavascriptInterface fun audio(i: Int) = ui { select(C.TRACK_TYPE_AUDIO, i) }
  /** i: index among its subtitle tracks; -1 turns them off. */
  @JavascriptInterface fun text(i: Int) = ui { cue = ""; select(C.TRACK_TYPE_TEXT, i) }

  /** Leaves the player: frees Media3 and makes the WebView opaque again. */
  @JavascriptInterface fun stop() = ui {
    main.removeCallbacks(ticker)
    player?.release()
    player = null
    view?.let { (it.parent as? ViewGroup)?.removeView(it) }
    view = null
    web.setBackgroundColor(Color.BLACK)
    snapshot = "{}"
  }

  /** The app went to the background. */
  fun onStop() = player?.pause()
}
