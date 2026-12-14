import androidx.compose.runtime.Composable
IconButton(onClick = {}) { Icon(icon, contentDescription = null) } // expect: android-icon-button-no-description
FloatingActionButton(onClick = {}) { Icon(icon, contentDescription = null) } // expect: android-icon-button-no-description
Box(modifier = Modifier.clickable {}) { Icon(icon, contentDescription = null) } // expect: android-icon-button-no-description
IconButton(onClick = {}) { Image(bitmap, contentDescription = null) } // expect: android-icon-button-no-description
IconButton(onClick = {}) { Icon(icon, contentDescription = "Save") }
IconButton(onClick = {}) { Text("Save"); Icon(icon, contentDescription = null) }
Row { Text("Save"); Icon(icon, contentDescription = null) }
Icon(icon, contentDescription = null)
IconButton(onClick = {}, modifier = Modifier.semantics { contentDescription = "Save" }) { Icon(icon, contentDescription = null) }
