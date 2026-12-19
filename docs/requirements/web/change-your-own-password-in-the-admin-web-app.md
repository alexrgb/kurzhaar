---
id: REQ-WEB-4A00
type: requirement
status: draft
links:
  decided-by:
    - ADR-FW1N
    - ADR-5F8M
---
### Requirement: Change your own password in the admin web app
The admin web app SHALL offer every signed-in user, whatever the role, a form to change their own password, even when the role has no other section.

#### Scenario: Form offered to every role {#S1}
- **WHEN** a viewer, an admin or an owner opens the app
- **THEN** a "Change password" control is offered

#### Scenario: Changed {#S2}
- **WHEN** the user enters the current password and a new one of 12 characters or more twice, and submits
- **THEN** the password is changed, the user stays signed in, the fields are cleared and a confirmation is shown

#### Scenario: Refused {#S3}
- **WHEN** the two new passwords differ, the new one is too short, or the server refuses the change (wrong current password, too many attempts)
- **THEN** nothing is sent for the first two cases, the server's reason is shown for the others, and the user stays on the form
