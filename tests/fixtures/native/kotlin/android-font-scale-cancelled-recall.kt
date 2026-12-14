import androidx.compose.runtime.Composable
Text("Body", fontSize = (16 / LocalDensity.current.fontScale).sp) // expect: android-font-scale-cancelled
Text("Body", fontSize = 16.sp / LocalConfiguration.current.fontScale) // expect: android-font-scale-cancelled
Text("Body", fontSize = with(density) { 16.dp.toSp() }) // expect: android-font-scale-cancelled
CompositionLocalProvider(LocalDensity provides Density(density, fontScale = 1f)) { Text("Body") } // expect: android-font-scale-cancelled
Text("Body", fontSize = 16.sp)
Text("Body", fontSize = scaledSize)
val height = with(density) { 16.dp.toSp() }
CompositionLocalProvider(LocalDensity provides Density(density, fontScale = scale)) { Text("Body") }
Text("Body", fontSize = 16.sp * LocalDensity.current.fontScale)
@Composable fun Float.scaledUnit() = (this / LocalDensity.current.fontScale).sp // expect: android-font-scale-cancelled
