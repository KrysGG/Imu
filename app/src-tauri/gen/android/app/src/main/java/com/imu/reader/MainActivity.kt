package com.imu.reader

import android.content.Intent
import android.net.Uri
import android.os.Bundle
import android.view.KeyEvent
import android.webkit.JavascriptInterface
import android.webkit.WebView
import androidx.activity.OnBackPressedCallback
import androidx.activity.enableEdgeToEdge
import com.imu.reader.manga.MangaServer
import com.imu.reader.video.NativeVideo
import kotlin.concurrent.thread

class MainActivity : TauriActivity() {
  private var web: WebView? = null
  @Volatile private var volumeKeys = false // set by the reader while it is open
  private var video: NativeVideo? = null

  override fun onCreate(savedInstanceState: Bundle?) {
    enableEdgeToEdge()
    super.onCreate(savedInstanceState)
    thread { MangaServer.get(application) } // loads extensions; the UI waits on it below
  }

  /** Where the UI finds the manga backend (api.js): its port and per-launch token. */
  override fun onWebViewCreate(webView: WebView) {
    val app = application
    webView.addJavascriptInterface(object {
      @JavascriptInterface fun port() = MangaServer.get(app).listeningPort
      @JavascriptInterface fun token() = MangaServer.get(app).token
      @JavascriptInterface fun volumeKeys(on: Boolean) { volumeKeys = on }
      // The update banner (update.js): hands the APK link to the browser, which downloads it.
      @JavascriptInterface fun openUrl(url: String) {
        if (url.startsWith("https://github.com/")) startActivity(Intent(Intent.ACTION_VIEW, Uri.parse(url)))
      }
    }, "ImuManga")
    web = webView
    video = NativeVideo(this, webView).also { webView.addJavascriptInterface(it, "ImuVideo") }

    // Back steps back inside Imu (page, then Home) instead of closing it; at Home it leaves Imu
    // running in the background, like the home button. Added after Wry's, so it runs first.
    onBackPressedDispatcher.addCallback(this, object : OnBackPressedCallback(true) {
      override fun handleOnBackPressed() {
        webView.evaluateJavascript("window.imuBack ? window.imuBack() : false") { handled ->
          if (handled != "true") moveTaskToBack(true)
        }
      }
    })
  }

  override fun onStop() {
    super.onStop()
    video?.onStop()
  }

  /** In the reader, volume down/up turn the page (or scroll the strip) instead of the volume. */
  override fun dispatchKeyEvent(e: KeyEvent): Boolean {
    val dir = when (e.keyCode) {
      KeyEvent.KEYCODE_VOLUME_DOWN -> 1
      KeyEvent.KEYCODE_VOLUME_UP -> -1
      else -> 0
    }
    if (dir == 0 || !volumeKeys) return super.dispatchKeyEvent(e)
    if (e.action == KeyEvent.ACTION_DOWN) web?.evaluateJavascript("window.imuVolume && window.imuVolume($dir)", null)
    return true
  }
}
