{
  python3,
  runCommandLocal,
}:

runCommandLocal "outdated" { meta.mainProgram = "outdated"; } /* bash */ ''
  install -D --mode=0755 ${./outdated.py} $out/bin/outdated
  substituteInPlace $out/bin/outdated --replace-fail '#!/usr/bin/env python3' '#!${python3.interpreter}'
''
