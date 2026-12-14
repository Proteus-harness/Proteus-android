package dev.proteus.remote

import org.junit.Assert.*
import org.junit.Test

class ComposerChoicesTest {
    private val model = SessionSetting(
        "model", "Model", "opaque:2",
        listOf(
            SessionOption("opaque:1", "Atlas", "Для коротких задач"),
            SessionOption("opaque:2", "Orion", null),
        ),
    )
    private val effort = SessionSetting(
        "reasoning_effort", "Reasoning effort", "",
        listOf(
            SessionOption("", "По умолчанию", "Let the provider choose the reasoning effort"),
            SessionOption("opaque:3", "high", "High reasoning effort"),
        ),
    )

    @Test fun availableControlsStayInModelThenEffortOrder() {
        assertEquals(listOf(model, effort), ComposerChoices.fields(listOf(effort, model)))
        assertEquals(listOf(effort), ComposerChoices.fields(listOf(model.copy(options = emptyList()), effort)))
        assertEquals(listOf(model), ComposerChoices.fields(listOf(model)))
        assertTrue(ComposerChoices.fields(emptyList()).isEmpty())
        assertTrue(ComposerChoices.fields(listOf(model.copy(id = "other"))).isEmpty())
        assertEquals("Orion", ComposerChoices.current(model))
        assertEquals("По умолчанию", ComposerChoices.current(effort))
        assertEquals("Рассуждения", ComposerChoices.current(effort.copy(value = "unknown")))
    }

    @Test fun directPickersKeepTheSameSettingAfterAnOptionsRefresh() {
        assertEquals(model, ComposerPanel.MODEL.setting(listOf(effort, model)))
        assertEquals(effort, ComposerPanel.EFFORT.setting(listOf(effort, model)))
        assertNull(ComposerPanel.MODEL.setting(listOf(effort)))
        assertNull(ComposerPanel.EFFORT.setting(listOf(model)))
        assertNull(ComposerPanel.EFFORT.setting(listOf(effort.copy(options = emptyList()))))
    }

    @Test fun labelsAreRussianButDoNotChangeTheActualSelectionOrExposeTheDefaultExplanation() {
        val expected = mapOf(
            "default" to "По умолчанию", "none" to "Без рассуждений", "minimal" to "Минимальный",
            "low" to "Низкий", "medium" to "Средний", "high" to "Высокий", "xhigh" to "Очень высокий",
            "Max" to "Максимальный", "Ultra" to "Ультра", "persistent" to "Постоянный",
        )
        for ((name, translated) in expected) {
            val option = effort.options.first().copy(name = name)
            assertEquals(translated, ComposerChoices.label(effort.id, option))
            assertNull(ComposerChoices.detail(effort.id, option))
            assertEquals("", option.value)
        }
        assertEquals("high", ComposerChoices.label(model.id, effort.options.last()))
        assertEquals("Высокий", ComposerChoices.current(effort.copy(value = "opaque:3")))
        assertEquals("opaque:3", effort.options.last().value)
        assertNull(ComposerChoices.detail(model.id, effort.options.first()))
    }

    @Test fun searchPreservesDesktopOrderingAndOpaqueValuesEvenForDuplicateNames() {
        val many = model.copy(options = List(40) { SessionOption("v$it", "Модель " + it % 10, null) })
        assertTrue(many.options.size > ComposerChoices.SEARCH_THRESHOLD)
        assertSame(many.options, ComposerChoices.search(many, "   "))
        assertEquals(listOf("v1", "v11", "v21", "v31"), ComposerChoices.search(many, " модель 1 ").map { it.value })
        assertEquals("opaque:1", ComposerChoices.search(model, "Коротких").single().value)
        assertEquals("opaque:3", ComposerChoices.search(effort, "выс").single().value)
        assertTrue(ComposerChoices.search(effort, "provider").isEmpty())
        assertTrue(ComposerChoices.search(model, "opaque").isEmpty())
    }

    @Test fun modelLabelsAreNeverShortenedInSearchOrInTheAccessibleValue() {
        val long = "Имя длинной модели ".repeat(80).trim()
        assertEquals(long, ComposerChoices.label(model.id, model.options.first().copy(name = long)))
    }

    @Test fun providerGroupsAndSelectionComeFromDesktopEvenWhenModelNamesMatch() {
        val first = "route:" + "1".repeat(64)
        val second = "route:" + "2".repeat(64)
        val response = Reply.read("""{"type":"options","chat":"c","settings":[{
            "id":"model","name":"Модель","value":"$second","options":[
                {"name":"Atlas","value":"$first","group":"ChatGPT"},
                {"name":"Atlas","value":"$second","group":"Мой API"},
                {"name":"Orion","value":"legacy"}
            ]}]}""")
        val field = Reply.options(response, "c").single()
        assertEquals(listOf("ChatGPT", "Мой API", null), field.options.map { it.group })
        assertEquals("Atlas", ComposerChoices.current(field))
        assertEquals(second, ComposerChoices.search(field, "мой api").single().value)
        assertEquals(first, ComposerChoices.search(field, "ChatGPT").single().value)
        assertEquals(2, ComposerChoices.search(field, "Atlas").size)
        assertTrue(ComposerChoices.search(field, "route:").isEmpty())
    }

    @Test fun stepperUsesOnlyActualStepsInTheOrderGivenByTheProvider() {
        val levels = listOf("low", "high", "max", "persistent")
        val full = effort.copy(options = listOf(
            SessionOption("_default", "По умолчанию", null),
        ) + levels.map { SessionOption("effort:$it", it, null) })
        assertEquals(levels, full.effortSteps().map { it.name })
        assertEquals("effort:persistent", full.effortSteps().last().value)
        assertEquals("opaque:3", effort.effortSteps().single().value)
    }
}
