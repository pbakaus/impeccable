import androidx.compose.runtime.Composable
IconButton(onClick = {}) { Icon(icon, contentDescription = null) } // expect: android-icon-button-no-description
FloatingActionButton(onClick = {}) { Image(bitmap, contentDescription = null) } // expect: android-icon-button-no-description
Row(Modifier.clickable {}) { Text("Group"); IconButton(onClick = {}) { Icon(icon, contentDescription = null) } } // expect: android-icon-button-no-description
Column(Modifier.clickable {}) { Text("Group"); FloatingActionButton(onClick = {}) { Icon(icon, contentDescription = null) } } // expect: android-icon-button-no-description
Row(Modifier.clickable {}) { Icon(icon, contentDescription = null); Text("Open") }
Box(Modifier.clickable {}) { Text("Open"); Image(bitmap, contentDescription = null) }
Column(Modifier.combinedClickable(onClick = {})) { Icon(icon, contentDescription = null); Text("Open") }
Row(Modifier.clickable {}) { Surface(onClick = {}) { Icon(icon, contentDescription = null) }; Text("Open") } // expect: android-icon-button-no-description
Box(Modifier.clickable {}) { Card(onClick = {}) { Image(bitmap, contentDescription = null) }; Text("Open") } // expect: android-icon-button-no-description
Column(Modifier.clickable {}) { Box(Modifier.clickable {}) { Icon(icon, contentDescription = null) }; Text("Open") } // expect: android-icon-button-no-description
Row { Box(Modifier.clickable {}) { Icon(icon, contentDescription = null) }; Text("Unrelated") } // expect: android-icon-button-no-description
Row(Modifier.clickable {}) { Icon(icon, contentDescription = null) } // expect: android-icon-button-no-description
Row(Modifier.clickable {}) { Box(Modifier.clickable {}) { Icon(icon, contentDescription = null) }; TextButton(onClick = {}) { Text("Separate action") } } // expect: android-icon-button-no-description
@Composable fun CaptionLabel() { Text("Open") }
Row(Modifier.clickable {}) { Icon(icon, contentDescription = null); CaptionLabel() }
Box(Modifier.clickable {}) { Image(bitmap, contentDescription = null); CaptionLabel() }
Column(Modifier.combinedClickable(onClick = {})) { Icon(icon, contentDescription = null); Column { CaptionLabel() } }
Row(Modifier.clickable {}) { Icon(icon, contentDescription = null); Text("") } // expect: android-icon-button-no-description
Box(Modifier.clickable {}) { Image(bitmap, contentDescription = null); Text(text = "") } // expect: android-icon-button-no-description
