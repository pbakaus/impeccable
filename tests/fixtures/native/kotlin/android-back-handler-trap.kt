import androidx.compose.runtime.Composable
BackHandler {} // expect: android-back-handler-trap
BackHandler(enabled = true) {} // expect: android-back-handler-trap
BackHandler { Log.d("Back", "Pressed") } // expect: android-back-handler-trap
BackHandler { println("Back") } // expect: android-back-handler-trap
BackHandler { navigateBack() }
BackHandler(enabled = false) {}
BackHandler(enabled = open) { close() }
Text("BackHandler {}")
// BackHandler {}
