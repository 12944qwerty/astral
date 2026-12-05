use astral_tools::discord_types::render;
use serde_json::json;

#[test]
fn renders_classes_enums_and_snowflakes() {
    let spec = json!({"components": {"schemas": {
        "MessageResponse": {"type": "object", "required": ["id", "type"], "properties": {
            "id": {"$ref": "#/components/schemas/SnowflakeType"},
            "type": {"$ref": "#/components/schemas/MessageType"},
            "content": {"type": ["string", "null"], "description": "The text\n of the message"},
            "embeds": {"type": "array", "items": {"$ref": "#/components/schemas/MessageEmbedResponse"}}
        }},
        "MessageEmbedResponse": {"type": "object", "properties": {"title": {"type": "string"}}},
        "MessageType": {"type": "integer", "oneOf": [{"title": "DEFAULT", "const": 0}, {"title": "REPLY", "const": 19}]},
        "SnowflakeType": {"type": "string", "format": "snowflake"},
        "Unused": {"type": "object", "properties": {"x": {"type": "string"}}}
    }}});
    let rendered = render(&spec);
    assert!(rendered.starts_with("---@meta discord\n"));
    assert!(rendered.contains("---@class discord.Message\n---@field content? string The text of the message\n---@field embeds? discord.MessageEmbed[]\n---@field id discord.SnowflakeType\n---@field type discord.MessageType\n"));
    assert!(
        rendered.contains("---@alias discord.MessageType\n---| 0 # DEFAULT\n---| 19 # REPLY\n")
    );
    assert!(rendered.contains("---@alias discord.SnowflakeType astral.Snowflake\n"));
    assert!(!rendered.contains("Unused"));
}
