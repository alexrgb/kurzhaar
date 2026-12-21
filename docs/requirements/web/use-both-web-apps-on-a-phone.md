---
id: REQ-WEB-9KX7
type: requirement
status: draft
links:
  decided-by:
    - ADR-FW1N
---
### Requirement: Use both web apps on a phone
The dashboard and the admin web apps SHALL be usable on a phone-sized screen of 360 CSS pixels wide: no page SHALL scroll sideways, every control SHALL be easy to hit with a finger, and a table wider than the screen SHALL scroll inside its own card.

#### Scenario: No sideways page scroll {#S1}
- **WHEN** any screen of either web app (sign-in, statistics, sites, keys, users, change password) is shown at 360 pixels wide
- **THEN** the page is not wider than the screen

#### Scenario: Controls fit a finger {#S2}
- **WHEN** a screen is narrower than 600 pixels
- **THEN** buttons and fields are at least 40 pixels tall and their text is at least 16 pixels, so the browser does not zoom in when a field is focused

#### Scenario: Wide tables scroll inside the card {#S3}
- **WHEN** a table is wider than its card on a narrow screen
- **THEN** the card scrolls sideways and the rest of the page stays still

#### Scenario: Wide screens unchanged {#S4}
- **WHEN** the screen is 600 pixels wide or more
- **THEN** the layout is the same as before
