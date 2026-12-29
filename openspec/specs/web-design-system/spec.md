# Specification: Web Design System

## Purpose

Define the web design system requirements for PRPL.

## Requirements

### Requirement: Shared controls and meaningful previews
The design system SHALL render working controls from a common token source and PRPL interaction model.

#### Scenario: Change a token
- **WHEN** a theme or spacing token changes
- **THEN** the component studio, portal, IDE and performance controls resolve the same updated role
- **AND** invalid token references fail at the source and a correction restores generation

#### Scenario: Operate the studio
- **WHEN** a user changes settings, cancels reset and then confirms it using the keyboard
- **THEN** the Web preview contains actual controls with accurate focus, names, errors and announcements
- **AND** the terminal renders the same state transitions and the source pane stays separate

#### Scenario: Display evidence
- **WHEN** a preview has only generated bindings or lacks a physical GPU result
- **THEN** the UI names the available output and suppresses unsupported parity claims
- **AND** a verified capture restores the specific qualified result
