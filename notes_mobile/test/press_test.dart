// Echoes' press on Notes' glass buttons (ui/glass.dart, ui/press.dart): only with Glass on.
import 'package:flutter/cupertino.dart';
import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:notes/theme.dart';
import 'package:notes/ui/glass.dart';

void main() {
  for (final on in [true, false]) {
    testWidgets('a held glass button ${on ? 'grows and plays out' : 'stays put without Glass'}', (t) async {
      Palette.glassOn = on;
      var taps = 0;
      await t.pumpWidget(MaterialApp(
        theme: ThemeData(brightness: Brightness.dark),
        home: Center(child: GlassButton(icon: CupertinoIcons.share, onTap: () => taps++)),
      ));
      Iterable<Transform> scaled() => t.widgetList<Transform>(find.descendant(of: find.byType(GlassButton), matching: find.byType(Transform))).where((x) => x.transform.getMaxScaleOnAxis() > 1.001);
      final g = await t.startGesture(t.getCenter(find.byType(GlassButton)));
      for (var k = 0; k < 5; k++) {
        await t.pump(const Duration(milliseconds: 16));
      }
      expect(scaled().isNotEmpty, on);
      await g.up();
      for (var k = 0; k < 40; k++) {
        await t.pump(const Duration(milliseconds: 16));
      }
      expect(scaled().isEmpty, isTrue);
      expect(taps, 1);
    });
  }
}
