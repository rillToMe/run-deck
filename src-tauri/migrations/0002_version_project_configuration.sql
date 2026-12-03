UPDATE projects
SET configuration_json = json_object(
    'schema_version', 1,
    'project', json(configuration_json)
)
WHERE json_valid(configuration_json) = 1
  AND json_type(configuration_json, '$.schema_version') IS NULL;
