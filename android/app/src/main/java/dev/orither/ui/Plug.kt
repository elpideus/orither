package dev.orither.ui

import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import android.content.IntentFilter
import android.os.BatteryManager
import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.animation.core.spring
import androidx.compose.animation.core.tween
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.layout.aspectRatio
import androidx.compose.material3.MaterialTheme
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.geometry.CornerRadius
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Rect
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.Path
import androidx.compose.ui.graphics.StrokeCap
import androidx.compose.ui.graphics.StrokeJoin
import androidx.compose.ui.graphics.drawscope.DrawScope
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.graphics.drawscope.scale
import androidx.compose.ui.unit.dp
import androidx.core.content.ContextCompat
import kotlinx.coroutines.channels.awaitClose
import kotlinx.coroutines.flow.Flow
import kotlinx.coroutines.flow.callbackFlow
import kotlinx.coroutines.flow.distinctUntilChanged

/** What this phone's USB port is connected to. */
internal enum class Plug {
    OUT,

    /** Power, and nobody at the other end: a charger, or a cable without wires for data, which no computer sees either. */
    CHARGES,

    /** A computer. */
    IN,
}

/** Android's own word for the USB port, which it keeps for whoever asks later. Its name is public in all but the documentation. */
private const val USB_STATE = "android.hardware.usb.action.USB_STATE"
private const val USB_CONNECTED = "connected"

/** What the port is connected to, now and from then on. */
internal fun plugs(context: Context): Flow<Plug> = callbackFlow {
    var computer = false
    var power = false
    val receiver = object : BroadcastReceiver() {
        override fun onReceive(context: Context, intent: Intent) {
            when (intent.action) {
                USB_STATE -> computer = intent.getBooleanExtra(USB_CONNECTED, false)
                else -> power = intent.getIntExtra(BatteryManager.EXTRA_PLUGGED, 0) and (BatteryManager.BATTERY_PLUGGED_USB or BatteryManager.BATTERY_PLUGGED_AC) != 0
            }
            trySend(if (computer) Plug.IN else if (power) Plug.CHARGES else Plug.OUT)
        }
    }
    val news = IntentFilter(USB_STATE).apply { addAction(Intent.ACTION_BATTERY_CHANGED) }
    ContextCompat.registerReceiver(context, receiver, news, ContextCompat.RECEIVER_NOT_EXPORTED)
    awaitClose { context.unregisterReceiver(receiver) }
}.distinctUntilChanged()

private val Drawn = Size(600f, 340f)
private const val APP = 24f

/** How far the plug is below the phone while it is out. */
private const val APART = 24f

private fun grid(columns: Int, rows: Int, left: Float, top: Float, step: Float) =
    List(columns * rows) { Offset(left + it % columns * step, top + it / columns * step) }

private val OnPhone = grid(3, 3, 60f, 60f, 34f) + grid(3, 1, 60f, 204f, 34f)
private val OnComputer = grid(4, 2, 357f, 64f, 50f)

/** The names at the side of Orither's window: how far down each is, and how long. */
private val Names = listOf(73f to 30f, 93f to 38f, 107f to 32f, 121f to 36f, 135f to 28f)

/** The phone, the cable and Orither on the computer, as the computer draws them. Plugged in, the phone's apps are there too. */
@Composable
internal fun CableDrawing(plugged: Boolean, modifier: Modifier = Modifier) {
    val scheme = MaterialTheme.colorScheme
    val apart by animateFloatAsState(if (plugged) 0f else APART, spring(dampingRatio = 0.8f, stiffness = 180f), label = "plug")
    val arrived by animateFloatAsState(if (plugged) 1f else 0f, tween(300, if (plugged) 350 else 0), label = "apps")
    Canvas(modifier.aspectRatio(Drawn.width / Drawn.height)) {
        val scale = size.width / Drawn.width
        // Drawn small, the lines keep a thickness that can be seen.
        val line = Stroke(maxOf(2f, 1.5.dp.toPx() / scale), join = StrokeJoin.Round, cap = StrokeCap.Round)
        val wire = Stroke(maxOf(3f, 2.5.dp.toPx() / scale), join = StrokeJoin.Round, cap = StrokeCap.Round)
        val app = scheme.onSurface.copy(alpha = 0.1f)
        scale(scale, Offset.Zero) {
            box(Rect(44f, 20f, 168f, 256f), 22f, scheme.page, scheme.outline, line)
            drawLine(scheme.outline, Offset(96f, 40f), Offset(116f, 40f), line.width, StrokeCap.Round)
            OnPhone.forEach { drawRoundRect(app, it, Size(APP, APP), CornerRadius(6f)) }

            box(Rect(262f, 40f, 552f, 236f), 14f, scheme.page, scheme.outline, line)
            val base = Path().apply {
                moveTo(238f, 236f)
                lineTo(576f, 236f)
                lineTo(567f, 250f)
                lineTo(247f, 250f)
                close()
            }
            drawPath(base, scheme.page)
            drawPath(base, scheme.outline, style = line)
            val pane = Stroke(line.width / 2)
            box(Rect(277f, 55f, 339f, 221f), 8f, scheme.card, scheme.edge, pane)
            Names.forEach { (y, width) -> drawLine(app, Offset(289f, y), Offset(289f + width, y), 5f, StrokeCap.Round) }
            OnComputer.forEach { drawRoundRect(app.copy(alpha = app.alpha * arrived), it, Size(APP, APP), CornerRadius(6f)) }
            for (left in listOf(354f, 451f)) {
                box(Rect(left, 162f, left + 86f, 221f), 6f, scheme.card.copy(alpha = arrived), scheme.edge.copy(alpha = arrived), pane)
            }

            drawPath(wire(apart), scheme.primary, style = wire)
            drawRoundRect(scheme.primary, Offset(97f, 256f + apart), Size(18f, 22f), CornerRadius(4f))
        }
    }
}

private fun DrawScope.box(at: Rect, corner: Float, fill: Color, edge: Color, line: Stroke) {
    drawRoundRect(fill, at.topLeft, at.size, CornerRadius(corner))
    drawRoundRect(edge, at.topLeft, at.size, CornerRadius(corner), line)
}

/** From the plug, down and over to the back of the computer. */
private fun wire(apart: Float) = Path().apply {
    moveTo(106f, 278f + apart)
    lineTo(106f, 306f)
    arcTo(Rect(106f, 286f, 146f, 326f), 180f, -90f, false)
    lineTo(198f, 326f)
    arcTo(Rect(178f, 286f, 218f, 326f), 90f, -90f, false)
    lineTo(218f, 263f)
    arcTo(Rect(218f, 243f, 258f, 283f), 180f, 90f, false)
}
