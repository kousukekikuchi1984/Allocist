"""Minimal JSON Schema (draft 2020-12 subset) checker, stdlib only.

Supports exactly the constructs used by contracts/v0.1/*.schema.json:
$ref (local), type, const, enum, pattern, min/maxLength, minimum/maximum,
required, additionalProperties (false or schema), propertyNames,
maxProperties, items, min/maxItems, uniqueItems, oneOf, allOf, if/then,
not+required.  It exists so fixture shapes can be checked against the
frozen schemas without importing a production validator.  Unsupported
keywords raise ValueError rather than being silently ignored.
"""

import json
import re

SUPPORTED = {
    "$schema", "title", "$defs", "type", "const", "enum", "pattern",
    "minLength", "maxLength", "minimum", "maximum", "required",
    "additionalProperties", "propertyNames", "maxProperties", "items",
    "minItems", "maxItems", "uniqueItems", "oneOf", "allOf", "if", "then",
    "not", "properties", "$ref", "contains",
}


def _resolve(ref, root):
    assert ref.startswith("#/"), ref
    node = root
    for part in ref[2:].split("/"):
        node = node[part.replace("~1", "/").replace("~0", "~")]
    return node


def check(instance, schema, root=None, path="$"):
    root = schema if root is None else root
    for key in schema:
        if key not in SUPPORTED:
            raise ValueError(f"unsupported schema keyword {key!r} at {path}")
    errors = []
    if "$ref" in schema:
        errors += check(instance, _resolve(schema["$ref"], root), root, path)
    if "const" in schema and instance != schema["const"]:
        errors.append(f"{path}: const {schema['const']!r}")
    if "enum" in schema and instance not in schema["enum"]:
        errors.append(f"{path}: enum")
    t = schema.get("type")
    if t is not None:
        ok = {
            "object": isinstance(instance, dict),
            "array": isinstance(instance, list),
            "string": isinstance(instance, str),
            "boolean": isinstance(instance, bool),
            "integer": isinstance(instance, int) and not isinstance(instance, bool),
            "number": isinstance(instance, (int, float)) and not isinstance(instance, bool),
        }[t]
        if isinstance(instance, float) and t == "integer" and instance.is_integer():
            ok = True
        if not ok:
            errors.append(f"{path}: type {t}")
            return errors
    if isinstance(instance, str):
        if "pattern" in schema and not re.search(schema["pattern"], instance):
            errors.append(f"{path}: pattern")
        if "minLength" in schema and len(instance) < schema["minLength"]:
            errors.append(f"{path}: minLength")
        if "maxLength" in schema and len(instance) > schema["maxLength"]:
            errors.append(f"{path}: maxLength")
    if isinstance(instance, (int, float)) and not isinstance(instance, bool):
        if "minimum" in schema and instance < schema["minimum"]:
            errors.append(f"{path}: minimum")
        if "maximum" in schema and instance > schema["maximum"]:
            errors.append(f"{path}: maximum")
    if isinstance(instance, dict):
        for req in schema.get("required", []):
            if req not in instance:
                errors.append(f"{path}.{req}: required")
        if "maxProperties" in schema and len(instance) > schema["maxProperties"]:
            errors.append(f"{path}: maxProperties")
        props = schema.get("properties", {})
        for k, v in instance.items():
            if "propertyNames" in schema:
                errors += check(k, schema["propertyNames"], root, f"{path}.<key>")
            if k in props:
                errors += check(v, props[k], root, f"{path}.{k}")
            elif "additionalProperties" in schema:
                ap = schema["additionalProperties"]
                if ap is False:
                    errors.append(f"{path}.{k}: additionalProperty")
                elif isinstance(ap, dict):
                    errors += check(v, ap, root, f"{path}.{k}")
    if isinstance(instance, list):
        if "minItems" in schema and len(instance) < schema["minItems"]:
            errors.append(f"{path}: minItems")
        if "maxItems" in schema and len(instance) > schema["maxItems"]:
            errors.append(f"{path}: maxItems")
        if schema.get("uniqueItems"):
            seen = [json.dumps(x, sort_keys=True) for x in instance]
            if len(set(seen)) != len(seen):
                errors.append(f"{path}: uniqueItems")
        if "items" in schema:
            for i, item in enumerate(instance):
                errors += check(item, schema["items"], root, f"{path}[{i}]")
        if "contains" in schema:
            if not any(not check(item, schema["contains"], root, path)
                       for item in instance):
                errors.append(f"{path}: contains")
    if "oneOf" in schema:
        matches = sum(1 for sub in schema["oneOf"] if not check(instance, sub, root, path))
        if matches != 1:
            errors.append(f"{path}: oneOf matched {matches}")
    for sub in schema.get("allOf", []):
        errors += check(instance, sub, root, path)
    if "if" in schema:
        if not check(instance, schema["if"], root, path):
            if "then" in schema:
                errors += check(instance, schema["then"], root, path)
    if "not" in schema:
        if not check(instance, schema["not"], root, path):
            errors.append(f"{path}: not")
    return errors


def load_schema(path):
    with open(path, encoding="utf-8") as fh:
        return json.load(fh)
