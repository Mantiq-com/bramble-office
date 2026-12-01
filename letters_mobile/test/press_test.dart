// The toolbar's press under Glass (press.dart, a port of kn-ui press.rs): the same curves as
// the desktop's, and a frame of a held press drawn by the real toolbar.
import 'dart:io';
import 'dart:ui' as ui;

import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:letters/desktop/press.dart';
import 'package:letters/desktop/toolbar.dart';

Map<String, dynamic> _chrome({required bool glass}) => {
      'light': false,
      'glass': glass,
      'toolbarMode': 0,
      'title': 'Report',
      'toolbar': [
        for (final id in ['View', 'Zoom', 'Space', 'Insert', 'Table', 'Chart', 'Text', 'Shape', 'Space', 'Format', 'Document'])
          {'id': id, 'label': id, 'tip': id, 'icon': id, 'enabled': true, 'pressed': false},
      ],
    };

void main() {
  test('a press eases out in 55 ms and a tap still shows 150 ms', () {
    for (final (t, want) in [(0.0, 0.25), (0.017, 0.67), (0.033, 0.85), (0.05, 0.99)]) {
      expect(pressLook(1, null, 1 + t).grow, closeTo(want, 0.1));
    }
    expect(pressLook(1, 1.07, 1.149).grow, greaterThan(0.99));
    final g = pressLook(1, 1.07, 1.215).grow;
    expect(g < 0 && g > -0.09, isTrue);
    expect(pressLook(1, 1.07, 1.3).grow.abs(), lessThan(1e-6));
    expect(pressLook(1, 1.07, 1.37).light, 0);
    expect(pressLook(1, 1.07, 1.2).front, closeTo(40, 0.01));
  });

  test('the capsule grows a point each end, the light only in dark mode', () {
    expect(pressGrow(1, 0.5), const Offset(1, 0.3));
    expect(lightAmp(80, false), closeTo(0.16, 1e-9));
    expect(lightAmp(300, false), closeTo(0.02, 1e-9));
    expect(lightAmp(80, true), 0);
    expect(glowAt(0, null), 1);
    expect(glowAt(75, null), lessThan(0.05));
  });

  for (final glass in [true, false]) {
    testWidgets('a held press ${glass ? 'grows the capsule and its icons' : 'without Glass changes nothing'}', (t) async {
      await t.binding.setSurfaceSize(const Size(900, 60));
      final key = GlobalKey();
      final pressed = <String>[];
      await t.pumpWidget(MaterialApp(
        home: Scaffold(
          backgroundColor: const Color(0xFF202020),
          body: RepaintBoundary(key: key, child: DesktopToolbar(chrome: _chrome(glass: glass), onPressed: (id, _) => pressed.add(id))),
        ),
      ));
      Iterable<Transform> scaled() => t.widgetList<Transform>(find.descendant(of: find.byType(DesktopToolbar), matching: find.byType(Transform))).where((x) => x.transform.getMaxScaleOnAxis() > 1.001);
      final insert = t.getRect(find.byTooltip(Platform.environment['PRESS_ON'] ?? 'Table'));
      final g = await t.startGesture(insert.center);
      for (var k = 0; k < 5; k++) {
        await t.pump(const Duration(milliseconds: 16));
      }
      expect(scaled().isNotEmpty, glass);
      if (Platform.environment['PRESS_PNG'] != null) {
        await t.runAsync(() async {
          final img = await (key.currentContext!.findRenderObject() as dynamic).toImage(pixelRatio: 2.0) as ui.Image;
          final png = await img.toByteData(format: ui.ImageByteFormat.png);
          File('${Platform.environment['PRESS_PNG']}/press-${glass ? 'glass' : 'plain'}.png').writeAsBytesSync(png!.buffer.asUint8List());
        });
      }
      await g.up();
      for (var k = 0; k < 40; k++) {
        await t.pump(const Duration(milliseconds: 16));
      }
      expect(scaled().isEmpty, isTrue);
      // (the press doesn't take the tap from the button)
      expect(pressed, [Platform.environment['PRESS_ON'] ?? 'Table']);
    });
  }
}
