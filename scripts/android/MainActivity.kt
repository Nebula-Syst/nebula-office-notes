package com.nebulasyst.office.notes

import android.annotation.SuppressLint
import android.content.Context
import android.os.Build
import android.os.Bundle
import android.print.PrintAttributes
import android.print.PrintManager
import android.view.View
import android.webkit.JavascriptInterface
import android.webkit.WebView
import androidx.activity.OnBackPressedCallback
import androidx.activity.enableEdgeToEdge
import androidx.core.graphics.Insets
import androidx.core.view.ViewCompat
import androidx.core.view.WindowCompat
import androidx.core.view.WindowInsetsCompat

/**
 * What the page can't do by itself on Android. The page reaches it as
 * `window.NebulaScreen` (src/lib/mobile.js).
 */
class MainActivity : TauriActivity() {
  /** The page answers the Back button itself. */
  override val handleBackNavigation = false

  /** The system bars: top, right, bottom and left, in CSS pixels. */
  @Volatile private var margins = "0,0,0,0"

  override fun onCreate(savedInstanceState: Bundle?) {
    enableEdgeToEdge()
    super.onCreate(savedInstanceState)
    if (Build.VERSION.SDK_INT >= 29) window.isNavigationBarContrastEnforced = false
  }

  @SuppressLint("JavascriptInterface")
  override fun onWebViewCreate(webView: WebView) {
    webView.addJavascriptInterface(Screen(webView), "NebulaScreen")

    ViewCompat.setOnApplyWindowInsetsListener(webView) { view, insets ->
      val bars = insets.getInsets(WindowInsetsCompat.Type.systemBars() or WindowInsetsCompat.Type.displayCutout())
      val keyboard = insets.getInsets(WindowInsetsCompat.Type.ime()).bottom
      // The page ends where the keyboard starts, so what is being written stays in view.
      (view.parent as? View)?.setPadding(0, 0, 0, keyboard)
      val density = view.resources.displayMetrics.density
      margins = listOf(bars.top, bars.right, if (keyboard > 0) 0 else bars.bottom, bars.left).joinToString(",") { "${it / density}" }
      webView.evaluateJavascript("dispatchEvent(new Event('nebula-screen'))", null)
      // Newer WebViews would make room for the keyboard a second time.
      ViewCompat.onApplyWindowInsets(view, WindowInsetsCompat.Builder(insets).setInsets(WindowInsetsCompat.Type.ime(), Insets.NONE).build())
    }

    onBackPressedDispatcher.addCallback(this, object : OnBackPressedCallback(true) {
      override fun handleOnBackPressed() {
        webView.evaluateJavascript("Boolean(window.__nebulaBack && window.__nebulaBack())") { handled ->
          if (handled != "true") moveTaskToBack(true)
        }
      }
    })
  }

  inner class Screen(private val webView: WebView) {
    @JavascriptInterface fun margins() = margins

    /** The bars' icons contrast with the app's theme, which may not be the system's. */
    @JavascriptInterface fun dark(on: Boolean) = runOnUiThread {
      WindowCompat.getInsetsController(window, window.decorView).run {
        isAppearanceLightStatusBars = !on
        isAppearanceLightNavigationBars = !on
      }
    }

    /** window.print() does nothing in a WebView. */
    @JavascriptInterface fun print(title: String) = runOnUiThread {
      val printer = getSystemService(Context.PRINT_SERVICE) as PrintManager
      printer.print(title, webView.createPrintDocumentAdapter(title), PrintAttributes.Builder().build())
    }
  }
}
