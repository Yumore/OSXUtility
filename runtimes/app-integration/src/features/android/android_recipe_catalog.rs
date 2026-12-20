use app_core::android_recipe::AndroidRecipeCatalog;
use app_core::error::AppError;

const EMBEDDED_RECIPE_CATALOG: &str =
    include_str!("../../../../../configs/android-cleanad/recipe-catalog.json");

#[derive(Clone, Debug, Default)]
pub struct AndroidRecipeCatalogProvider;

impl AndroidRecipeCatalogProvider {
    pub fn load(&self) -> Result<AndroidRecipeCatalog, AppError> {
        AndroidRecipeCatalog::parse(EMBEDDED_RECIPE_CATALOG)
            .map_err(|error| AppError::new(format!("内置 Android 机型配方目录校验失败：{error}")))
    }
}

#[cfg(test)]
mod tests {
    use super::AndroidRecipeCatalogProvider;
    use app_core::android_recipe::AndroidRecipeImplementationStatus;

    #[test]
    fn embedded_catalog_loads_without_promoting_unmapped_recipes() {
        let catalog = AndroidRecipeCatalogProvider
            .load()
            .expect("embedded Android recipe catalog should validate");

        assert_eq!(catalog.recipes.len(), 38);
        for recipe in &catalog.recipes {
            let report = crate::AndroidRecipeRunner::preview_source_semantics(&catalog, &recipe.id).unwrap();
            assert_eq!(report.steps.len(), recipe.source_steps.len());
            assert_eq!(report.executable_step_count, 0);
        }
        assert!(catalog.recipes.iter().all(|recipe| {
            recipe.implementation_status == AndroidRecipeImplementationStatus::DiagnosticOnly
                && recipe.actions.is_empty()
        }));
    }
}
