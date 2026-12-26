package app.linkagent

import kotlin.math.sin

/** Whether the laptop's screens, keyboard and mouse are dark, or only the keyboard and the mouse. */
data class Lamps(val out: Boolean = false, val dark: Boolean = false)

/** A small moving picture of a keyboard. */
object Lamp {
    fun keys(x: Int, y: Int, t: Float) = if (x % 2 == 0 && y % 2 == 1) 0.35f + 0.65f * (0.5f + 0.5f * sin(t * 1.1f - x * 0.15f)) else 0f
}

const val MOUSE_RULE = "sudo cp tools/60-linkagent-mouse.rules /etc/udev/rules.d/"
