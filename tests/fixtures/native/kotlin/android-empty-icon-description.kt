import androidx.compose.runtime.Composable
IconButton(onClick = {}) { Icon(symbol, contentDescription = "") } // expect: android-icon-button-no-description
FloatingActionButton(onClick = {}) { Image(bitmap, contentDescription = "  ") } // expect: android-icon-button-no-description
Surface(onClick = {}) { Icon(symbol, contentDescription = "") } // expect: android-icon-button-no-description
Box(Modifier.clickable {}) { Icon(symbol, contentDescription = "") } // expect: android-icon-button-no-description
IconButton(onClick = {}) { Icon(symbol, contentDescription = "Open") }
Box(Modifier.clickable(onClickLabel = "Open") {}) { Icon(symbol, contentDescription = "") }
IconButton(onClick = {}, modifier = Modifier.semantics { contentDescription = "Open" }) { Icon(symbol, contentDescription = "") }
Row { Text("Open"); Icon(symbol, contentDescription = "") }
Image(bitmap, contentDescription = null)
