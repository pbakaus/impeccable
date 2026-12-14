import androidx.compose.runtime.Composable
Text(
  "Tiny",
  fontSize = 9.sp // expect: android-tiny-text
)
AlertDialog(confirmButton = { Text(
  "Action",
  modifier = Modifier.clickable {} // expect: android-clickable-text-not-button
) })
IconButton(
  onClick = {},
  modifier = Modifier.size(30.dp) // expect: android-small-touch-target
) { Icon(icon, contentDescription = "Save") }
Text("Body", fontSize = 16.sp)
Text("Body")
IconButton(onClick = {}) { Icon(icon, contentDescription = "Save") }
Image(bitmap, contentDescription = null)
