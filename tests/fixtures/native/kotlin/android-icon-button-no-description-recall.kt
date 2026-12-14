import androidx.compose.runtime.Composable
Surface(onClick = {}) { Icon(icon, contentDescription = null) } // expect: android-icon-button-no-description
Card(onClick = {}) { Image(bitmap, contentDescription = null) } // expect: android-icon-button-no-description
Box(modifier = Modifier.clickable {}) { Icon(icon, contentDescription = null) } // expect: android-icon-button-no-description
Surface(onClick = {}, modifier = Modifier.padding(8.dp)) { Image(bitmap, contentDescription = null) } // expect: android-icon-button-no-description
Surface(onClick = {}) { Icon(icon, contentDescription = "Save") }
Card(onClick = {}) { Text("Save"); Icon(icon, contentDescription = null) }
Surface { Icon(icon, contentDescription = null) }
Box(modifier = Modifier.clickable {}.semantics { contentDescription = "Save" }) { Icon(icon, contentDescription = null) }
Card(onClick = {}, modifier = Modifier.clearAndSetSemantics { contentDescription = "Save" }) { Icon(icon, contentDescription = null) }
