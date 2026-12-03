// Presentations handed over by other apps (doc_files.dart): the names they open under.
import 'package:flutter_test/flutter_test.dart';
import 'package:keydeck/doc_files.dart';

void main() {
  test('presentations open under a name the engine reads', () {
    expect(openName('Talk.key', null), 'Talk.key');
    // a PowerPoint show opens as a presentation
    expect(openName('Show.ppsx', null), 'Show.pptx');
    expect(openName('deck', 'application/vnd.openxmlformats-officedocument.presentationml.presentation'), 'deck.pptx');
    expect(openName('Old.ppt', 'application/vnd.ms-powerpoint'), isNull);
    expect(writable, {'pptx', 'key'});
  });
}
