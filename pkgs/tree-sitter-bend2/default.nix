{ tree-sitter }:

tree-sitter.buildGrammar {
  language = "bend";
  version = "2.0.41";
  src = ./.;
  generate = true;
  meta.changelog = "https://github.com/bendlang/bend/releases";
}
