package com.imu.reader

import android.os.Bundle
import android.webkit.JavascriptInterface
import android.webkit.WebView
import androidx.activity.enableEdgeToEdge
import com.imu.reader.manga.MangaServer
import kotlin.concurrent.thread

class MainActivity : TauriActivity() {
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
    }, "ImuManga")
  }
}
