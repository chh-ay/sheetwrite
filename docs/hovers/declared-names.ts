/**
 * The names a sample's script binds at its top level. A hover prelude leaves
 * out the host state among them (`preludeWithout`), so what the sample
 * declares has one declaration, the sample's own.
 */
import type { BindingName, SourceFile } from "typescript/ast";
import {
  isClassDeclaration,
  isEnumDeclaration,
  isFunctionDeclaration,
  isIdentifier,
  isImportDeclaration,
  isImportEqualsDeclaration,
  isInterfaceDeclaration,
  isModuleDeclaration,
  isNamedImports,
  isTypeAliasDeclaration,
  isVariableStatement,
} from "typescript/ast/is";

/** Adds what a variable's name binds: `a` and `b` of `const { a, rest: [b] } = value`. */
function add_bound_names(name: BindingName, names: Set<string>): void {
  if (isIdentifier(name)) {
    names.add(name.text);
    return;
  }
  for (const element of name.elements) {
    // An array pattern's hole (`[, second]`) is an element without a name.
    if (element.name) add_bound_names(element.name, names);
  }
}

/** The names the top-level statements of `source_file` bind: its imports and declarations. */
export function declaredNames(source_file: SourceFile): Set<string> {
  const names = new Set<string>();
  for (const statement of source_file.statements) {
    if (isImportDeclaration(statement)) {
      const clause = statement.importClause;
      if (clause?.name) names.add(clause.name.text);
      const bindings = clause?.namedBindings;
      if (bindings === undefined) continue;
      if (isNamedImports(bindings)) {
        for (const specifier of bindings.elements) names.add(specifier.name.text);
      } else names.add(bindings.name.text);
    } else if (isVariableStatement(statement)) {
      for (const declaration of statement.declarationList.declarations) {
        add_bound_names(declaration.name, names);
      }
    } else if (
      isFunctionDeclaration(statement) ||
      isClassDeclaration(statement) ||
      isInterfaceDeclaration(statement) ||
      isTypeAliasDeclaration(statement) ||
      isEnumDeclaration(statement) ||
      isModuleDeclaration(statement) ||
      isImportEqualsDeclaration(statement)
    ) {
      // `export default function () {}` has no name, and `declare module "x"` a string for one.
      if (statement.name && isIdentifier(statement.name)) names.add(statement.name.text);
    }
  }
  return names;
}
