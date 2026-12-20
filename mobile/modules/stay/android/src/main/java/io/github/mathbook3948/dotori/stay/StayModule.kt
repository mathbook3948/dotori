package io.github.mathbook3948.dotori.stay

import expo.modules.kotlin.modules.Module
import expo.modules.kotlin.modules.ModuleDefinition

class StayModule : Module() {
  override fun definition() = ModuleDefinition {
    Name("DotoriStay")

    Function("start") { title: String, text: String, channel: String ->
      val context = appContext.reactContext ?: return@Function false
      StayService.start(context, title, text, channel)
    }

    Function("staying") {
      StayService.running
    }

    Function("stop") {
      appContext.reactContext?.let { StayService.stop(it) }
      Unit
    }
  }
}
