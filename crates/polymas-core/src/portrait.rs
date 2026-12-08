use crate::error::{Error, Result, require};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::sync::OnceLock;

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AgentPortrait {
    pub version: u32,
    pub fields: BTreeMap<String, String>,
}

struct Catalog {
    instruction: String,
    fields: BTreeSet<String>,
}

fn catalog() -> &'static Catalog {
    static CATALOG: OnceLock<Catalog> = OnceLock::new();
    #[derive(Deserialize)]
    struct Field {
        id: String,
    }
    #[derive(Deserialize)]
    struct Group {
        fields: Vec<Field>,
    }
    #[derive(Deserialize)]
    struct Data {
        instruction: String,
        groups: Vec<Group>,
    }

    CATALOG.get_or_init(|| {
        let data: Data =
            serde_json::from_str(include_str!("../../../contracts/portrait-fields.json"))
                .expect("portrait catalog is bundled with the application");
        Catalog {
            instruction: data.instruction,
            fields: data
                .groups
                .into_iter()
                .flat_map(|group| group.fields.into_iter().map(|field| field.id))
                .collect(),
        }
    })
}

impl AgentPortrait {
    pub fn next(&self, mut fields: BTreeMap<String, String>) -> Result<Self> {
        require(
            fields.keys().all(|id| catalog().fields.contains(id)),
            "Неизвестное поле портрета",
        )?;
        require(
            fields.values().map(String::len).sum::<usize>() <= 16_384,
            "Портрет превышает 16 КиБ текста",
        )?;
        fields.retain(|_, value| !value.trim().is_empty());
        if self.fields == fields {
            return Ok(self.clone());
        }
        let version = self
            .version
            .checked_add(1)
            .ok_or_else(|| Error::Conflict("Исчерпан счётчик версий портрета".into()))?;
        Ok(Self { version, fields })
    }

    pub fn instructions(&self) -> Result<Option<String>> {
        if self.fields.is_empty() {
            return Ok(None);
        }
        Ok(Some(format!(
            "{}\n\nПОРТРЕТ АГЕНТА\n{}",
            catalog().instruction,
            serde_json::to_string(&self.fields)?
        )))
    }
}
