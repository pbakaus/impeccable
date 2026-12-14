import androidx.compose.runtime.Composable
Text("Live", fontSize = 9.sp) // expect: android-tiny-text
IconButton(onClick = {}) { Icon(icon, contentDescription = null) } // expect: android-icon-button-no-description
Box(Modifier.clickable {}.size(28.dp)) { Text("Live") } // expect: android-small-touch-target
@Preview
@Composable fun Samples() { Text("Sample", fontSize = 9.sp) }
@Preview(name = "Card") @Composable fun Gallery() { IconButton(onClick = {}) { Icon(icon, contentDescription = null) } }
@Preview @Composable fun Tile() = Text("Sample", fontSize = 9.sp)
@Preview(device = Devices.PHONE) @Composable fun InputSample() { Box(Modifier.clickable {}.size(28.dp)) { Text("Sample") } }
Text("Live", fontSize = 14.sp)
@Composable fun ImageRenderer(content: @Composable () -> Unit) { content() }
ImageRenderer { Text("Live", fontSize = 9.sp) } // expect: android-tiny-text
