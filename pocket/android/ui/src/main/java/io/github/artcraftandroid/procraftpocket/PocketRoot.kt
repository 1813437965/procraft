package io.github.artcraftandroid.procraftpocket

import android.app.Activity
import android.content.Context
import android.content.ContextWrapper
import android.view.View
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.SideEffect
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalView
import androidx.core.view.WindowCompat
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.LifecycleEventObserver
import androidx.lifecycle.compose.LocalLifecycleOwner
import androidx.lifecycle.viewmodel.compose.viewModel

/**
 * Pocket's interface, whole: what a hosting activity shows, dark unless the light interface is on.
 * Its screens learn how much wider than the measured phone this one is ([LocalWidthExtra]).
 */
@Composable
fun PocketRoot(vm: PocketViewModel = viewModel(), switchInterface: ((String?) -> Unit)? = null) {
    // the clock and the status icons dark over the light interface, light over the dark one
    val view = LocalView.current
    val light = vm.lightInterface
    if (!view.isInEditMode) SideEffect { systemBarIcons(view, light) }
    // the app coming to the front or going away: the open artwork's canvas follows, saved as it goes
    val lifecycle = LocalLifecycleOwner.current.lifecycle
    DisposableEffect(lifecycle) {
        val watch = LifecycleEventObserver { _, event ->
            if (event == Lifecycle.Event.ON_START) vm.appInFront(true)
            if (event == Lifecycle.Event.ON_STOP) vm.appInFront(false)
        }
        lifecycle.addObserver(watch)
        onDispose { lifecycle.removeObserver(watch) }
    }
    PocketTheme(light = vm.lightInterface) {
        CompositionLocalProvider(LocalInterfaceSwitch provides switchInterface) {
            BoxWithConstraints(Modifier.fillMaxSize()) {
                CompositionLocalProvider(LocalWidthExtra provides widthExtra(maxWidth, maxWidth > maxHeight)) {
                    when (vm.screen) {
                        PocketScreen.Gallery -> PocketGallery(vm)
                        is PocketScreen.Canvas -> PocketCanvas(vm)
                    }
                    // a save or the graphics gone wrong, told over whichever screen shows
                    NoticeCard(vm)
                }
            }
        }
    }
}

/**
 * Whether the system bars' icons are drawn dark: over the light interface (otherwise light, over
 * the dark one). The bar of buttons at the foot then takes a light shade behind them, not the
 * phone's own dark one.
 */
fun darkSystemIcons(light: Boolean): Boolean = light

private fun systemBarIcons(view: View, light: Boolean) {
    var context: Context? = view.context
    while (context is ContextWrapper && context !is Activity) context = context.baseContext
    val window = (context as? Activity)?.window ?: return
    val bars = WindowCompat.getInsetsController(window, view)
    bars.isAppearanceLightStatusBars = darkSystemIcons(light)
    bars.isAppearanceLightNavigationBars = darkSystemIcons(light)
}
