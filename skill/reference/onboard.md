> **Additional context needed**: the "aha moment" you want users to reach, and users' experience level.

Get users to first value as fast as possible. Onboarding's job is not to teach every feature; its job is to reach the moment that proves the product is worth their time.

## Assess Onboarding Needs

Identify: (1) **the challenge** (what users want to accomplish, where they stall or drop off, the target aha moment), (2) **the users** (beginner/expert/mixed, motivation, time budget, prior competitor habits), and (3) **success** (minimum concepts needed, key first action, completion and time-to-value metrics).

## Core Principles

- **Show, don't tell**: teach inside working product UI with real actions and progressive disclosure, not separate passive tutorials.
- **Make it optional**: let experienced users skip upfront onboarding and never trap them behind unskippable flows.
- **Time to value**: teach the 20% that delivers 80% of value; defer advanced features to contextual discovery.
- **Context over ceremony**: surface tooltips, hints, and empty-state guidance right where the user needs them.
- **Respect intelligence**: stay concise and never patronize users with obvious explanations.

## Onboarding Patterns

- **Initial onboarding**: clear welcome value prop with honest time estimate and Skip option; minimal account fields explaining why each is asked (smart defaults, social login when helpful); introduce 1-3 core concepts interactively with progress (`step 1 of 3`); guide to a real first success using pre-populated templates/examples and clear next steps.
- **Contextual discovery**: point dismissable tooltips (`Don't show again` + optional `Learn more`) directly at relevant controls on first encounter; keep feature announcements brief, actionable, and dismissable; reveal complexity progressively with subtle badges on unused features.
- **Guided tours & interactive tutorials**: use only for complex interfaces, major redesigns, or high-stakes domain workflows. Keep tours to 3-7 interactive workflow-focused steps ("Create a project", not "This is the project button") with spotlighting, free navigation, Skip, sample data, and replay from Help. Use sandboxed interactive tutorials with clear objectives, validation, and a graduation state when hands-on practice is needed.
- **In-product help**: contextual `?` triggers near complex controls, `Learn more` links, searchable help center, and visible shortcut hints (`⌘K`).

## Empty State Design

A first-use empty state carries all five parts below. Other types stay lighter: a user-cleared state needs a light touch, and a no-results state mostly needs a way out.

1. **What will be here**: brief label ("Your recent projects will appear here").
2. **Why it matters**: one-line value statement.
3. **How to get started**: primary CTA plus template/example option (`[Create project]` or `[Import from template]`).
4. **Visual interest**: purposeful icon or illustration, not bare text on a blank page.
5. **Contextual help**: short optional link (`Need help getting started? [Watch 2-min tutorial]`).

Match copy to state type: **first use** (value + template), **user cleared** (light touch, easy recreate), **no results** (suggest new query / clear filters), **no permissions** (explain why + how to request access), **error state** (explain failure + retry).

## Implementation Patterns

**Tooltip libraries**: Floating UI, Tippy.js
**Tour libraries**: Driver.js, React Joyride (both MIT)
**Modals**: focus trap, backdrop, Esc to close
**State & analytics**: track completion, skip rate, drop-off points, and dismissals so returning users never see completed onboarding again. Namespace `localStorage` keys by user ID and version so shared browsers never bleed progress across accounts:

```javascript
localStorage.setItem('onboarding-completed:v1:' + userId, 'true');
localStorage.setItem('feature-tooltip-seen-reports:v1:' + userId, 'true');
```

Avoid long mandatory flows, repeated dismissed tooltips, blocking tours that freeze the whole UI, disconnected tutorial modes, hidden Skip controls, or re-triggering initial onboarding for returning users.

## Verify Onboarding Quality

Measure with real users: time to completion, comprehension, next-step action rate, skip rate (high skips signal friction or low value), completion rate, and time to first value.

When users hit the aha moment fast without dropping off, hand off to `{{command_prefix}}impeccable polish` for the final pass.
