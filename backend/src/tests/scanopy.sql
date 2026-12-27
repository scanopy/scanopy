--
-- PostgreSQL database dump
--

\restrict TUpnkLrxD6QaUbjuV6kYJW9vCMYQu0lx0pf3nTIFJcpcaaF0tCSEquO1KKlXMqb

-- Dumped from database version 17.12
-- Dumped by pg_dump version 17.12

SET statement_timeout = 0;
SET lock_timeout = 0;
SET idle_in_transaction_session_timeout = 0;
SET transaction_timeout = 0;
SET client_encoding = 'UTF8';
SET standard_conforming_strings = on;
SELECT pg_catalog.set_config('search_path', '', false);
SET check_function_bodies = false;
SET xmloption = content;
SET client_min_messages = warning;
SET row_security = off;

ALTER TABLE IF EXISTS ONLY public.vlans DROP CONSTRAINT IF EXISTS vlans_snapshot_id_fkey;
ALTER TABLE IF EXISTS ONLY public.vlans DROP CONSTRAINT IF EXISTS vlans_site_id_fkey;
ALTER TABLE IF EXISTS ONLY public.vlans DROP CONSTRAINT IF EXISTS vlans_last_discovery_fk;
ALTER TABLE IF EXISTS ONLY public.vlans DROP CONSTRAINT IF EXISTS vlans_first_discovery_fk;
ALTER TABLE IF EXISTS ONLY public.users DROP CONSTRAINT IF EXISTS users_organization_id_fkey;
ALTER TABLE IF EXISTS ONLY public.user_api_keys DROP CONSTRAINT IF EXISTS user_api_keys_user_id_fkey;
ALTER TABLE IF EXISTS ONLY public.user_api_keys DROP CONSTRAINT IF EXISTS user_api_keys_organization_id_fkey;
ALTER TABLE IF EXISTS ONLY public.topologies DROP CONSTRAINT IF EXISTS topologies_site_id_fkey;
ALTER TABLE IF EXISTS ONLY public.terms_acceptances DROP CONSTRAINT IF EXISTS terms_acceptances_user_id_fkey;
ALTER TABLE IF EXISTS ONLY public.terms_acceptances DROP CONSTRAINT IF EXISTS terms_acceptances_organization_id_fkey;
ALTER TABLE IF EXISTS ONLY public.tags DROP CONSTRAINT IF EXISTS tags_tag_group_id_fkey;
ALTER TABLE IF EXISTS ONLY public.tags DROP CONSTRAINT IF EXISTS tags_snapshot_id_fkey;
ALTER TABLE IF EXISTS ONLY public.tags DROP CONSTRAINT IF EXISTS tags_organization_id_fkey;
ALTER TABLE IF EXISTS ONLY public.tag_groups DROP CONSTRAINT IF EXISTS tag_groups_organization_id_fkey;
ALTER TABLE IF EXISTS ONLY public.subnets DROP CONSTRAINT IF EXISTS subnets_virtualization_service_id_fkey;
ALTER TABLE IF EXISTS ONLY public.subnets DROP CONSTRAINT IF EXISTS subnets_snapshot_id_fkey;
ALTER TABLE IF EXISTS ONLY public.subnets DROP CONSTRAINT IF EXISTS subnets_site_id_fkey;
ALTER TABLE IF EXISTS ONLY public.subnets DROP CONSTRAINT IF EXISTS subnets_last_discovery_fk;
ALTER TABLE IF EXISTS ONLY public.subnets DROP CONSTRAINT IF EXISTS subnets_first_discovery_fk;
ALTER TABLE IF EXISTS ONLY public.subnet_vlans DROP CONSTRAINT IF EXISTS subnet_vlans_vlan_id_fkey;
ALTER TABLE IF EXISTS ONLY public.subnet_vlans DROP CONSTRAINT IF EXISTS subnet_vlans_subnet_id_fkey;
ALTER TABLE IF EXISTS ONLY public.subnet_vlans DROP CONSTRAINT IF EXISTS subnet_vlans_snapshot_id_fkey;
ALTER TABLE IF EXISTS ONLY public.snapshots DROP CONSTRAINT IF EXISTS snapshots_site_id_fkey;
ALTER TABLE IF EXISTS ONLY public.snapshots DROP CONSTRAINT IF EXISTS snapshots_created_by_user_id_fkey;
ALTER TABLE IF EXISTS ONLY public.site_credentials DROP CONSTRAINT IF EXISTS site_credentials_site_id_fkey;
ALTER TABLE IF EXISTS ONLY public.site_credentials DROP CONSTRAINT IF EXISTS site_credentials_credential_id_fkey;
ALTER TABLE IF EXISTS ONLY public.site_assignments DROP CONSTRAINT IF EXISTS site_assignments_user_id_fkey;
ALTER TABLE IF EXISTS ONLY public.site_assignments DROP CONSTRAINT IF EXISTS site_assignments_site_id_fkey;
ALTER TABLE IF EXISTS ONLY public.site_assignments DROP CONSTRAINT IF EXISTS site_assignments_organization_id_fkey;
ALTER TABLE IF EXISTS ONLY public.site_assignments DROP CONSTRAINT IF EXISTS site_assignments_invite_id_fkey;
ALTER TABLE IF EXISTS ONLY public.site_assignments DROP CONSTRAINT IF EXISTS site_assignments_api_key_id_fkey;
ALTER TABLE IF EXISTS ONLY public.shares DROP CONSTRAINT IF EXISTS shares_topology_id_fkey;
ALTER TABLE IF EXISTS ONLY public.shares DROP CONSTRAINT IF EXISTS shares_site_id_fkey;
ALTER TABLE IF EXISTS ONLY public.shares DROP CONSTRAINT IF EXISTS shares_created_by_fkey;
ALTER TABLE IF EXISTS ONLY public.services DROP CONSTRAINT IF EXISTS services_virtualization_service_id_fkey;
ALTER TABLE IF EXISTS ONLY public.services DROP CONSTRAINT IF EXISTS services_snapshot_id_fkey;
ALTER TABLE IF EXISTS ONLY public.services DROP CONSTRAINT IF EXISTS services_site_id_fkey;
ALTER TABLE IF EXISTS ONLY public.services DROP CONSTRAINT IF EXISTS services_last_discovery_fk;
ALTER TABLE IF EXISTS ONLY public.services DROP CONSTRAINT IF EXISTS services_host_id_fkey;
ALTER TABLE IF EXISTS ONLY public.services DROP CONSTRAINT IF EXISTS services_first_discovery_fk;
ALTER TABLE IF EXISTS ONLY public.ports DROP CONSTRAINT IF EXISTS ports_snapshot_id_fkey;
ALTER TABLE IF EXISTS ONLY public.ports DROP CONSTRAINT IF EXISTS ports_site_id_fkey;
ALTER TABLE IF EXISTS ONLY public.ports DROP CONSTRAINT IF EXISTS ports_last_discovery_fk;
ALTER TABLE IF EXISTS ONLY public.ports DROP CONSTRAINT IF EXISTS ports_host_id_fkey;
ALTER TABLE IF EXISTS ONLY public.ports DROP CONSTRAINT IF EXISTS ports_first_discovery_fk;
ALTER TABLE IF EXISTS ONLY public.sites DROP CONSTRAINT IF EXISTS organization_id_fkey;
ALTER TABLE IF EXISTS ONLY public.servers DROP CONSTRAINT IF EXISTS license_instances_organization_id_fkey;
ALTER TABLE IF EXISTS ONLY public.ip_addresses DROP CONSTRAINT IF EXISTS ip_addresses_subnet_id_fkey;
ALTER TABLE IF EXISTS ONLY public.ip_addresses DROP CONSTRAINT IF EXISTS ip_addresses_snapshot_id_fkey;
ALTER TABLE IF EXISTS ONLY public.ip_addresses DROP CONSTRAINT IF EXISTS ip_addresses_site_id_fkey;
ALTER TABLE IF EXISTS ONLY public.ip_addresses DROP CONSTRAINT IF EXISTS ip_addresses_last_discovery_fk;
ALTER TABLE IF EXISTS ONLY public.ip_addresses DROP CONSTRAINT IF EXISTS ip_addresses_host_id_fkey;
ALTER TABLE IF EXISTS ONLY public.ip_addresses DROP CONSTRAINT IF EXISTS ip_addresses_first_discovery_fk;
ALTER TABLE IF EXISTS ONLY public.invites DROP CONSTRAINT IF EXISTS invites_organization_id_fkey;
ALTER TABLE IF EXISTS ONLY public.invites DROP CONSTRAINT IF EXISTS invites_created_by_fkey;
ALTER TABLE IF EXISTS ONLY public.interfaces DROP CONSTRAINT IF EXISTS interfaces_snapshot_id_fkey;
ALTER TABLE IF EXISTS ONLY public.interfaces DROP CONSTRAINT IF EXISTS interfaces_site_id_fkey;
ALTER TABLE IF EXISTS ONLY public.interfaces DROP CONSTRAINT IF EXISTS interfaces_native_vlan_id_fkey;
ALTER TABLE IF EXISTS ONLY public.interfaces DROP CONSTRAINT IF EXISTS interfaces_last_discovery_fk;
ALTER TABLE IF EXISTS ONLY public.interfaces DROP CONSTRAINT IF EXISTS interfaces_ip_address_id_fkey;
ALTER TABLE IF EXISTS ONLY public.interfaces DROP CONSTRAINT IF EXISTS interfaces_host_id_fkey;
ALTER TABLE IF EXISTS ONLY public.interfaces DROP CONSTRAINT IF EXISTS interfaces_first_discovery_fk;
ALTER TABLE IF EXISTS ONLY public.interface_neighbor_interfaces DROP CONSTRAINT IF EXISTS interface_neighbor_interfaces_snapshot_id_fkey;
ALTER TABLE IF EXISTS ONLY public.interface_neighbor_interfaces DROP CONSTRAINT IF EXISTS interface_neighbor_interfaces_site_id_fkey;
ALTER TABLE IF EXISTS ONLY public.interface_neighbor_interfaces DROP CONSTRAINT IF EXISTS interface_neighbor_interfaces_neighbor_interface_id_fkey;
ALTER TABLE IF EXISTS ONLY public.interface_neighbor_interfaces DROP CONSTRAINT IF EXISTS interface_neighbor_interfaces_interface_id_fkey;
ALTER TABLE IF EXISTS ONLY public.interface_neighbor_hosts DROP CONSTRAINT IF EXISTS interface_neighbor_hosts_snapshot_id_fkey;
ALTER TABLE IF EXISTS ONLY public.interface_neighbor_hosts DROP CONSTRAINT IF EXISTS interface_neighbor_hosts_site_id_fkey;
ALTER TABLE IF EXISTS ONLY public.interface_neighbor_hosts DROP CONSTRAINT IF EXISTS interface_neighbor_hosts_neighbor_host_id_fkey;
ALTER TABLE IF EXISTS ONLY public.interface_neighbor_hosts DROP CONSTRAINT IF EXISTS interface_neighbor_hosts_interface_id_fkey;
ALTER TABLE IF EXISTS ONLY public.interface_neighbor_candidates DROP CONSTRAINT IF EXISTS interface_neighbor_candidates_site_id_fkey;
ALTER TABLE IF EXISTS ONLY public.interface_neighbor_candidates DROP CONSTRAINT IF EXISTS interface_neighbor_candidates_interface_id_fkey;
ALTER TABLE IF EXISTS ONLY public.hosts DROP CONSTRAINT IF EXISTS hosts_virtualization_service_id_fkey;
ALTER TABLE IF EXISTS ONLY public.hosts DROP CONSTRAINT IF EXISTS hosts_virtualization_interface_id_fkey;
ALTER TABLE IF EXISTS ONLY public.hosts DROP CONSTRAINT IF EXISTS hosts_snapshot_id_fkey;
ALTER TABLE IF EXISTS ONLY public.hosts DROP CONSTRAINT IF EXISTS hosts_site_id_fkey;
ALTER TABLE IF EXISTS ONLY public.hosts DROP CONSTRAINT IF EXISTS hosts_last_discovery_fk;
ALTER TABLE IF EXISTS ONLY public.hosts DROP CONSTRAINT IF EXISTS hosts_first_discovery_fk;
ALTER TABLE IF EXISTS ONLY public.host_credentials DROP CONSTRAINT IF EXISTS host_credentials_host_id_fkey;
ALTER TABLE IF EXISTS ONLY public.host_credentials DROP CONSTRAINT IF EXISTS host_credentials_credential_id_fkey;
ALTER TABLE IF EXISTS ONLY public.dependency_members DROP CONSTRAINT IF EXISTS group_bindings_group_id_fkey;
ALTER TABLE IF EXISTS ONLY public.entity_tags DROP CONSTRAINT IF EXISTS entity_tags_tag_id_fkey;
ALTER TABLE IF EXISTS ONLY public.entity_tags DROP CONSTRAINT IF EXISTS entity_tags_snapshot_id_fkey;
ALTER TABLE IF EXISTS ONLY public.discovery_warnings DROP CONSTRAINT IF EXISTS discovery_warnings_subnet_id_fkey;
ALTER TABLE IF EXISTS ONLY public.discovery_warnings DROP CONSTRAINT IF EXISTS discovery_warnings_site_id_fkey;
ALTER TABLE IF EXISTS ONLY public.discovery_warnings DROP CONSTRAINT IF EXISTS discovery_warnings_remote_host_id_fkey;
ALTER TABLE IF EXISTS ONLY public.discovery_warnings DROP CONSTRAINT IF EXISTS discovery_warnings_host_id_fkey;
ALTER TABLE IF EXISTS ONLY public.discovery_warnings DROP CONSTRAINT IF EXISTS discovery_warnings_discovery_id_fkey;
ALTER TABLE IF EXISTS ONLY public.discovery_warnings DROP CONSTRAINT IF EXISTS discovery_warnings_credential_id_fkey;
ALTER TABLE IF EXISTS ONLY public.discovery_subnets DROP CONSTRAINT IF EXISTS discovery_subnets_subnet_id_fkey;
ALTER TABLE IF EXISTS ONLY public.discovery_subnets DROP CONSTRAINT IF EXISTS discovery_subnets_discovery_id_fkey;
ALTER TABLE IF EXISTS ONLY public.discovery DROP CONSTRAINT IF EXISTS discovery_site_id_fkey;
ALTER TABLE IF EXISTS ONLY public.discovery DROP CONSTRAINT IF EXISTS discovery_daemon_id_fkey;
ALTER TABLE IF EXISTS ONLY public.dependency_members DROP CONSTRAINT IF EXISTS dependency_members_snapshot_id_fkey;
ALTER TABLE IF EXISTS ONLY public.dependencies DROP CONSTRAINT IF EXISTS dependencies_snapshot_id_fkey;
ALTER TABLE IF EXISTS ONLY public.dependencies DROP CONSTRAINT IF EXISTS dependencies_site_id_fkey;
ALTER TABLE IF EXISTS ONLY public.daemons DROP CONSTRAINT IF EXISTS daemons_user_id_fkey;
ALTER TABLE IF EXISTS ONLY public.daemons DROP CONSTRAINT IF EXISTS daemons_site_id_fkey;
ALTER TABLE IF EXISTS ONLY public.daemons DROP CONSTRAINT IF EXISTS daemons_api_key_id_fkey;
ALTER TABLE IF EXISTS ONLY public.daemon_interfaced_subnets DROP CONSTRAINT IF EXISTS daemon_interfaced_subnets_subnet_id_fkey;
ALTER TABLE IF EXISTS ONLY public.daemon_interfaced_subnets DROP CONSTRAINT IF EXISTS daemon_interfaced_subnets_daemon_id_fkey;
ALTER TABLE IF EXISTS ONLY public.credentials DROP CONSTRAINT IF EXISTS credentials_organization_id_fkey;
ALTER TABLE IF EXISTS ONLY public.credentials DROP CONSTRAINT IF EXISTS credentials_login_credential_id_fkey;
ALTER TABLE IF EXISTS ONLY public.bindings DROP CONSTRAINT IF EXISTS bindings_snapshot_id_fkey;
ALTER TABLE IF EXISTS ONLY public.bindings DROP CONSTRAINT IF EXISTS bindings_site_id_fkey;
ALTER TABLE IF EXISTS ONLY public.bindings DROP CONSTRAINT IF EXISTS bindings_service_id_fkey;
ALTER TABLE IF EXISTS ONLY public.bindings DROP CONSTRAINT IF EXISTS bindings_port_id_fkey;
ALTER TABLE IF EXISTS ONLY public.bindings DROP CONSTRAINT IF EXISTS bindings_last_discovery_fk;
ALTER TABLE IF EXISTS ONLY public.bindings DROP CONSTRAINT IF EXISTS bindings_ip_address_id_fkey;
ALTER TABLE IF EXISTS ONLY public.bindings DROP CONSTRAINT IF EXISTS bindings_first_discovery_fk;
ALTER TABLE IF EXISTS ONLY public.api_keys DROP CONSTRAINT IF EXISTS api_keys_site_id_fkey;
ALTER TABLE IF EXISTS ONLY public.api_keys DROP CONSTRAINT IF EXISTS api_keys_daemon_id_fkey;
DROP TRIGGER IF EXISTS reassign_daemons_before_user_delete ON public.users;
DROP INDEX IF EXISTS public.site_assignments_user_scope;
DROP INDEX IF EXISTS public.site_assignments_site;
DROP INDEX IF EXISTS public.site_assignments_organization;
DROP INDEX IF EXISTS public.site_assignments_invite_scope;
DROP INDEX IF EXISTS public.site_assignments_api_key_scope;
DROP INDEX IF EXISTS public.idx_vlans_snapshot_id;
DROP INDEX IF EXISTS public.idx_vlans_site_number_live;
DROP INDEX IF EXISTS public.idx_vlans_site;
DROP INDEX IF EXISTS public.idx_vlans_live;
DROP INDEX IF EXISTS public.idx_vlans_lineage;
DROP INDEX IF EXISTS public.idx_vlans_as_of;
DROP INDEX IF EXISTS public.idx_users_password_reset_token;
DROP INDEX IF EXISTS public.idx_users_organization;
DROP INDEX IF EXISTS public.idx_users_oidc_provider_subject;
DROP INDEX IF EXISTS public.idx_users_email_verification_token;
DROP INDEX IF EXISTS public.idx_users_email_unsubscribe_token;
DROP INDEX IF EXISTS public.idx_users_email_lower;
DROP INDEX IF EXISTS public.idx_user_api_keys_user;
DROP INDEX IF EXISTS public.idx_user_api_keys_org;
DROP INDEX IF EXISTS public.idx_user_api_keys_key;
DROP INDEX IF EXISTS public.idx_topologies_site;
DROP INDEX IF EXISTS public.idx_terms_acceptances_user_id;
DROP INDEX IF EXISTS public.idx_terms_acceptances_user_deleted_at;
DROP INDEX IF EXISTS public.idx_terms_acceptances_organization_id;
DROP INDEX IF EXISTS public.idx_tags_tag_group_id;
DROP INDEX IF EXISTS public.idx_tags_snapshot_id;
DROP INDEX IF EXISTS public.idx_tags_organization;
DROP INDEX IF EXISTS public.idx_tags_org_name_live;
DROP INDEX IF EXISTS public.idx_tags_live;
DROP INDEX IF EXISTS public.idx_tags_lineage;
DROP INDEX IF EXISTS public.idx_tags_as_of;
DROP INDEX IF EXISTS public.idx_tag_groups_org_system;
DROP INDEX IF EXISTS public.idx_tag_groups_org_name;
DROP INDEX IF EXISTS public.idx_subnets_virtualization_service_id;
DROP INDEX IF EXISTS public.idx_subnets_snapshot_id;
DROP INDEX IF EXISTS public.idx_subnets_site;
DROP INDEX IF EXISTS public.idx_subnets_live;
DROP INDEX IF EXISTS public.idx_subnets_lineage;
DROP INDEX IF EXISTS public.idx_subnets_as_of;
DROP INDEX IF EXISTS public.idx_subnet_vlans_vlan;
DROP INDEX IF EXISTS public.idx_subnet_vlans_unique_live;
DROP INDEX IF EXISTS public.idx_subnet_vlans_subnet;
DROP INDEX IF EXISTS public.idx_subnet_vlans_snapshot_id;
DROP INDEX IF EXISTS public.idx_subnet_vlans_live;
DROP INDEX IF EXISTS public.idx_subnet_vlans_lineage;
DROP INDEX IF EXISTS public.idx_subnet_vlans_as_of;
DROP INDEX IF EXISTS public.idx_snapshots_site_taken_at;
DROP INDEX IF EXISTS public.idx_sites_owner_organization;
DROP INDEX IF EXISTS public.idx_shares_topology;
DROP INDEX IF EXISTS public.idx_shares_site;
DROP INDEX IF EXISTS public.idx_shares_enabled;
DROP INDEX IF EXISTS public.idx_services_virtualization_service_id;
DROP INDEX IF EXISTS public.idx_services_snapshot_id;
DROP INDEX IF EXISTS public.idx_services_site;
DROP INDEX IF EXISTS public.idx_services_live;
DROP INDEX IF EXISTS public.idx_services_lineage;
DROP INDEX IF EXISTS public.idx_services_host_position;
DROP INDEX IF EXISTS public.idx_services_host_id;
DROP INDEX IF EXISTS public.idx_services_as_of;
DROP INDEX IF EXISTS public.idx_servers_organization;
DROP INDEX IF EXISTS public.idx_servers_one_installing_per_class;
DROP INDEX IF EXISTS public.idx_release_announcements_version;
DROP INDEX IF EXISTS public.idx_ports_unique_live;
DROP INDEX IF EXISTS public.idx_ports_snapshot_id;
DROP INDEX IF EXISTS public.idx_ports_site;
DROP INDEX IF EXISTS public.idx_ports_number;
DROP INDEX IF EXISTS public.idx_ports_live;
DROP INDEX IF EXISTS public.idx_ports_lineage;
DROP INDEX IF EXISTS public.idx_ports_host;
DROP INDEX IF EXISTS public.idx_ports_as_of;
DROP INDEX IF EXISTS public.idx_organizations_stripe_customer;
DROP INDEX IF EXISTS public.idx_ip_addresses_unique_live;
DROP INDEX IF EXISTS public.idx_ip_addresses_subnet;
DROP INDEX IF EXISTS public.idx_ip_addresses_snapshot_id;
DROP INDEX IF EXISTS public.idx_ip_addresses_site_mac;
DROP INDEX IF EXISTS public.idx_ip_addresses_site;
DROP INDEX IF EXISTS public.idx_ip_addresses_live;
DROP INDEX IF EXISTS public.idx_ip_addresses_lineage;
DROP INDEX IF EXISTS public.idx_ip_addresses_host_mac;
DROP INDEX IF EXISTS public.idx_ip_addresses_host;
DROP INDEX IF EXISTS public.idx_ip_addresses_as_of;
DROP INDEX IF EXISTS public.idx_invites_organization;
DROP INDEX IF EXISTS public.idx_invites_expires_at;
DROP INDEX IF EXISTS public.idx_interfaces_snapshot_id;
DROP INDEX IF EXISTS public.idx_interfaces_site;
DROP INDEX IF EXISTS public.idx_interfaces_mac_address;
DROP INDEX IF EXISTS public.idx_interfaces_live;
DROP INDEX IF EXISTS public.idx_interfaces_lineage;
DROP INDEX IF EXISTS public.idx_interfaces_ip_address;
DROP INDEX IF EXISTS public.idx_interfaces_host_name_live;
DROP INDEX IF EXISTS public.idx_interfaces_host_if_index;
DROP INDEX IF EXISTS public.idx_interfaces_host;
DROP INDEX IF EXISTS public.idx_interfaces_as_of;
DROP INDEX IF EXISTS public.idx_interface_neighbor_interfaces_snapshot_id;
DROP INDEX IF EXISTS public.idx_interface_neighbor_interfaces_neighbor;
DROP INDEX IF EXISTS public.idx_interface_neighbor_interfaces_natural_key;
DROP INDEX IF EXISTS public.idx_interface_neighbor_interfaces_live;
DROP INDEX IF EXISTS public.idx_interface_neighbor_interfaces_lineage;
DROP INDEX IF EXISTS public.idx_interface_neighbor_interfaces_as_of;
DROP INDEX IF EXISTS public.idx_interface_neighbor_hosts_snapshot_id;
DROP INDEX IF EXISTS public.idx_interface_neighbor_hosts_neighbor;
DROP INDEX IF EXISTS public.idx_interface_neighbor_hosts_natural_key;
DROP INDEX IF EXISTS public.idx_interface_neighbor_hosts_live;
DROP INDEX IF EXISTS public.idx_interface_neighbor_hosts_lineage;
DROP INDEX IF EXISTS public.idx_interface_neighbor_hosts_as_of;
DROP INDEX IF EXISTS public.idx_interface_neighbor_candidates_site;
DROP INDEX IF EXISTS public.idx_interface_neighbor_candidates_interface;
DROP INDEX IF EXISTS public.idx_hosts_virtualization_service_id;
DROP INDEX IF EXISTS public.idx_hosts_virtualization_interface_id;
DROP INDEX IF EXISTS public.idx_hosts_snapshot_id;
DROP INDEX IF EXISTS public.idx_hosts_site;
DROP INDEX IF EXISTS public.idx_hosts_live;
DROP INDEX IF EXISTS public.idx_hosts_lineage;
DROP INDEX IF EXISTS public.idx_hosts_chassis_id;
DROP INDEX IF EXISTS public.idx_hosts_as_of;
DROP INDEX IF EXISTS public.idx_entity_tags_unique_live;
DROP INDEX IF EXISTS public.idx_entity_tags_tag_id;
DROP INDEX IF EXISTS public.idx_entity_tags_snapshot_id;
DROP INDEX IF EXISTS public.idx_entity_tags_live;
DROP INDEX IF EXISTS public.idx_entity_tags_lineage;
DROP INDEX IF EXISTS public.idx_entity_tags_entity;
DROP INDEX IF EXISTS public.idx_entity_tags_as_of;
DROP INDEX IF EXISTS public.idx_discovery_warnings_subnet;
DROP INDEX IF EXISTS public.idx_discovery_warnings_site;
DROP INDEX IF EXISTS public.idx_discovery_warnings_remote_host;
DROP INDEX IF EXISTS public.idx_discovery_warnings_host;
DROP INDEX IF EXISTS public.idx_discovery_warnings_discovery;
DROP INDEX IF EXISTS public.idx_discovery_warnings_credential;
DROP INDEX IF EXISTS public.idx_discovery_subnets_subnet_id;
DROP INDEX IF EXISTS public.idx_discovery_site;
DROP INDEX IF EXISTS public.idx_discovery_daemon;
DROP INDEX IF EXISTS public.idx_dependency_members_unique_live;
DROP INDEX IF EXISTS public.idx_dependency_members_snapshot_id;
DROP INDEX IF EXISTS public.idx_dependency_members_service;
DROP INDEX IF EXISTS public.idx_dependency_members_live;
DROP INDEX IF EXISTS public.idx_dependency_members_lineage;
DROP INDEX IF EXISTS public.idx_dependency_members_dependency;
DROP INDEX IF EXISTS public.idx_dependency_members_binding;
DROP INDEX IF EXISTS public.idx_dependency_members_as_of;
DROP INDEX IF EXISTS public.idx_dependencies_snapshot_id;
DROP INDEX IF EXISTS public.idx_dependencies_site;
DROP INDEX IF EXISTS public.idx_dependencies_live;
DROP INDEX IF EXISTS public.idx_dependencies_lineage;
DROP INDEX IF EXISTS public.idx_dependencies_as_of;
DROP INDEX IF EXISTS public.idx_daemons_site;
DROP INDEX IF EXISTS public.idx_daemons_api_key;
DROP INDEX IF EXISTS public.idx_daemon_interfaced_subnets_subnet_id;
DROP INDEX IF EXISTS public.idx_daemon_host_id;
DROP INDEX IF EXISTS public.idx_credentials_type;
DROP INDEX IF EXISTS public.idx_credentials_org;
DROP INDEX IF EXISTS public.idx_credentials_login_credential_id;
DROP INDEX IF EXISTS public.idx_bindings_snapshot_id;
DROP INDEX IF EXISTS public.idx_bindings_site;
DROP INDEX IF EXISTS public.idx_bindings_service;
DROP INDEX IF EXISTS public.idx_bindings_port;
DROP INDEX IF EXISTS public.idx_bindings_live;
DROP INDEX IF EXISTS public.idx_bindings_lineage;
DROP INDEX IF EXISTS public.idx_bindings_ip_address;
DROP INDEX IF EXISTS public.idx_bindings_as_of;
DROP INDEX IF EXISTS public.idx_api_keys_site;
DROP INDEX IF EXISTS public.idx_api_keys_key;
DROP INDEX IF EXISTS public.idx_api_keys_daemon_id;
ALTER TABLE IF EXISTS ONLY tower_sessions.session DROP CONSTRAINT IF EXISTS session_pkey;
ALTER TABLE IF EXISTS ONLY public.vlans DROP CONSTRAINT IF EXISTS vlans_pkey;
ALTER TABLE IF EXISTS ONLY public.users DROP CONSTRAINT IF EXISTS users_pkey;
ALTER TABLE IF EXISTS ONLY public.user_api_keys DROP CONSTRAINT IF EXISTS user_api_keys_pkey;
ALTER TABLE IF EXISTS ONLY public.user_api_keys DROP CONSTRAINT IF EXISTS user_api_keys_key_key;
ALTER TABLE IF EXISTS ONLY public.topologies DROP CONSTRAINT IF EXISTS topologies_pkey;
ALTER TABLE IF EXISTS ONLY public.terms_acceptances DROP CONSTRAINT IF EXISTS terms_acceptances_pkey;
ALTER TABLE IF EXISTS ONLY public.tags DROP CONSTRAINT IF EXISTS tags_pkey;
ALTER TABLE IF EXISTS ONLY public.tag_groups DROP CONSTRAINT IF EXISTS tag_groups_pkey;
ALTER TABLE IF EXISTS ONLY public.subnets DROP CONSTRAINT IF EXISTS subnets_pkey;
ALTER TABLE IF EXISTS ONLY public.subnet_vlans DROP CONSTRAINT IF EXISTS subnet_vlans_pkey;
ALTER TABLE IF EXISTS ONLY public.snapshots DROP CONSTRAINT IF EXISTS snapshots_pkey;
ALTER TABLE IF EXISTS ONLY public.sites DROP CONSTRAINT IF EXISTS sites_pkey;
ALTER TABLE IF EXISTS ONLY public.site_credentials DROP CONSTRAINT IF EXISTS site_credentials_pkey;
ALTER TABLE IF EXISTS ONLY public.site_assignments DROP CONSTRAINT IF EXISTS site_assignments_pkey;
ALTER TABLE IF EXISTS ONLY public.shares DROP CONSTRAINT IF EXISTS shares_pkey;
ALTER TABLE IF EXISTS ONLY public.services DROP CONSTRAINT IF EXISTS services_pkey;
ALTER TABLE IF EXISTS ONLY public.server_instance DROP CONSTRAINT IF EXISTS server_instance_pkey;
ALTER TABLE IF EXISTS ONLY public.release_announcements DROP CONSTRAINT IF EXISTS release_announcements_pkey;
ALTER TABLE IF EXISTS ONLY public.ports DROP CONSTRAINT IF EXISTS ports_pkey;
ALTER TABLE IF EXISTS ONLY public.organizations DROP CONSTRAINT IF EXISTS organizations_pkey;
ALTER TABLE IF EXISTS ONLY public.servers DROP CONSTRAINT IF EXISTS license_instances_pkey;
ALTER TABLE IF EXISTS ONLY public.ip_addresses DROP CONSTRAINT IF EXISTS ip_addresses_pkey;
ALTER TABLE IF EXISTS ONLY public.invites DROP CONSTRAINT IF EXISTS invites_pkey;
ALTER TABLE IF EXISTS ONLY public.interfaces DROP CONSTRAINT IF EXISTS interfaces_pkey;
ALTER TABLE IF EXISTS ONLY public.interface_neighbor_interfaces DROP CONSTRAINT IF EXISTS interface_neighbor_interfaces_pkey;
ALTER TABLE IF EXISTS ONLY public.interface_neighbor_hosts DROP CONSTRAINT IF EXISTS interface_neighbor_hosts_pkey;
ALTER TABLE IF EXISTS ONLY public.interface_neighbor_candidates DROP CONSTRAINT IF EXISTS interface_neighbor_candidates_pkey;
ALTER TABLE IF EXISTS ONLY public.hosts DROP CONSTRAINT IF EXISTS hosts_pkey;
ALTER TABLE IF EXISTS ONLY public.host_credentials DROP CONSTRAINT IF EXISTS host_credentials_pkey;
ALTER TABLE IF EXISTS ONLY public.dependencies DROP CONSTRAINT IF EXISTS groups_pkey;
ALTER TABLE IF EXISTS ONLY public.dependency_members DROP CONSTRAINT IF EXISTS group_bindings_pkey;
ALTER TABLE IF EXISTS ONLY public.entity_tags DROP CONSTRAINT IF EXISTS entity_tags_pkey;
ALTER TABLE IF EXISTS ONLY public.discovery_warnings DROP CONSTRAINT IF EXISTS discovery_warnings_pkey;
ALTER TABLE IF EXISTS ONLY public.discovery_subnets DROP CONSTRAINT IF EXISTS discovery_subnets_pkey;
ALTER TABLE IF EXISTS ONLY public.discovery DROP CONSTRAINT IF EXISTS discovery_pkey;
ALTER TABLE IF EXISTS ONLY public.daemons DROP CONSTRAINT IF EXISTS daemons_pkey;
ALTER TABLE IF EXISTS ONLY public.daemon_interfaced_subnets DROP CONSTRAINT IF EXISTS daemon_interfaced_subnets_pkey;
ALTER TABLE IF EXISTS ONLY public.credentials DROP CONSTRAINT IF EXISTS credentials_pkey;
ALTER TABLE IF EXISTS ONLY public.bindings DROP CONSTRAINT IF EXISTS bindings_pkey;
ALTER TABLE IF EXISTS ONLY public.api_keys DROP CONSTRAINT IF EXISTS api_keys_pkey;
ALTER TABLE IF EXISTS ONLY public.api_keys DROP CONSTRAINT IF EXISTS api_keys_key_key;
ALTER TABLE IF EXISTS ONLY public._sqlx_migrations DROP CONSTRAINT IF EXISTS _sqlx_migrations_pkey;
DROP TABLE IF EXISTS tower_sessions.session;
DROP TABLE IF EXISTS public.vlans;
DROP TABLE IF EXISTS public.users;
DROP TABLE IF EXISTS public.user_api_keys;
DROP TABLE IF EXISTS public.topologies;
DROP TABLE IF EXISTS public.terms_acceptances;
DROP TABLE IF EXISTS public.tags;
DROP TABLE IF EXISTS public.tag_groups;
DROP TABLE IF EXISTS public.subnets;
DROP TABLE IF EXISTS public.subnet_vlans;
DROP TABLE IF EXISTS public.snapshots;
DROP TABLE IF EXISTS public.sites;
DROP TABLE IF EXISTS public.site_credentials;
DROP TABLE IF EXISTS public.site_assignments;
DROP TABLE IF EXISTS public.shares;
DROP TABLE IF EXISTS public.services;
DROP TABLE IF EXISTS public.servers;
DROP TABLE IF EXISTS public.server_instance;
DROP TABLE IF EXISTS public.release_announcements;
DROP TABLE IF EXISTS public.ports;
DROP TABLE IF EXISTS public.organizations;
DROP TABLE IF EXISTS public.ip_addresses;
DROP TABLE IF EXISTS public.invites;
DROP TABLE IF EXISTS public.interfaces;
DROP TABLE IF EXISTS public.interface_neighbor_interfaces;
DROP TABLE IF EXISTS public.interface_neighbor_hosts;
DROP TABLE IF EXISTS public.interface_neighbor_candidates;
DROP TABLE IF EXISTS public.hosts;
DROP TABLE IF EXISTS public.host_credentials;
DROP TABLE IF EXISTS public.entity_tags;
DROP TABLE IF EXISTS public.discovery_warnings;
DROP TABLE IF EXISTS public.discovery_subnets;
DROP TABLE IF EXISTS public.discovery;
DROP TABLE IF EXISTS public.dependency_members;
DROP TABLE IF EXISTS public.dependencies;
DROP TABLE IF EXISTS public.daemons;
DROP TABLE IF EXISTS public.daemon_interfaced_subnets;
DROP TABLE IF EXISTS public.credentials;
DROP TABLE IF EXISTS public.bindings;
DROP TABLE IF EXISTS public.api_keys;
DROP TABLE IF EXISTS public._sqlx_migrations;
DROP FUNCTION IF EXISTS public.reassign_daemons_on_user_delete();
DROP EXTENSION IF EXISTS pgcrypto;
DROP SCHEMA IF EXISTS tower_sessions;
--
-- Name: tower_sessions; Type: SCHEMA; Schema: -; Owner: postgres
--

CREATE SCHEMA tower_sessions;


ALTER SCHEMA tower_sessions OWNER TO postgres;

--
-- Name: pgcrypto; Type: EXTENSION; Schema: -; Owner: -
--

CREATE EXTENSION IF NOT EXISTS pgcrypto WITH SCHEMA public;


--
-- Name: EXTENSION pgcrypto; Type: COMMENT; Schema: -; Owner: 
--

COMMENT ON EXTENSION pgcrypto IS 'cryptographic functions';


--
-- Name: reassign_daemons_on_user_delete(); Type: FUNCTION; Schema: public; Owner: postgres
--

CREATE FUNCTION public.reassign_daemons_on_user_delete() RETURNS trigger
    LANGUAGE plpgsql
    AS $$
DECLARE
    new_owner_id UUID;
BEGIN
    SELECT id INTO new_owner_id
    FROM users
    WHERE organization_id = OLD.organization_id
      AND permissions = 'Owner'
      AND id != OLD.id
    ORDER BY created_at ASC
    LIMIT 1;

    IF new_owner_id IS NOT NULL THEN
        UPDATE daemons
        SET user_id = new_owner_id
        WHERE user_id = OLD.id;
    END IF;

    RETURN OLD;
END;
$$;


ALTER FUNCTION public.reassign_daemons_on_user_delete() OWNER TO postgres;

SET default_tablespace = '';

SET default_table_access_method = heap;

--
-- Name: _sqlx_migrations; Type: TABLE; Schema: public; Owner: postgres
--

CREATE TABLE public._sqlx_migrations (
    version bigint NOT NULL,
    description text NOT NULL,
    installed_on timestamp with time zone DEFAULT now() NOT NULL,
    success boolean NOT NULL,
    checksum bytea NOT NULL,
    execution_time bigint NOT NULL
);


ALTER TABLE public._sqlx_migrations OWNER TO postgres;

--
-- Name: api_keys; Type: TABLE; Schema: public; Owner: postgres
--

CREATE TABLE public.api_keys (
    id uuid NOT NULL,
    key text NOT NULL,
    site_id uuid NOT NULL,
    name text NOT NULL,
    created_at timestamp with time zone DEFAULT now() NOT NULL,
    updated_at timestamp with time zone DEFAULT now() NOT NULL,
    last_used timestamp with time zone,
    expires_at timestamp with time zone,
    is_enabled boolean DEFAULT true NOT NULL,
    plaintext text,
    daemon_id uuid
);


ALTER TABLE public.api_keys OWNER TO postgres;

--
-- Name: bindings; Type: TABLE; Schema: public; Owner: postgres
--

CREATE TABLE public.bindings (
    id uuid NOT NULL,
    site_id uuid NOT NULL,
    service_id uuid NOT NULL,
    binding_type text NOT NULL,
    ip_address_id uuid,
    port_id uuid,
    created_at timestamp with time zone DEFAULT now() NOT NULL,
    updated_at timestamp with time zone DEFAULT now() NOT NULL,
    valid_from timestamp with time zone DEFAULT now() NOT NULL,
    valid_to timestamp with time zone,
    lineage_id uuid,
    last_seen_at timestamp with time zone DEFAULT now() NOT NULL,
    last_discovery_id uuid,
    first_discovery_id uuid,
    snapshot_id uuid,
    CONSTRAINT bindings_binding_type_check CHECK ((binding_type = ANY (ARRAY['IPAddress'::text, 'Port'::text]))),
    CONSTRAINT valid_binding CHECK ((((binding_type = 'IPAddress'::text) AND (ip_address_id IS NOT NULL) AND (port_id IS NULL)) OR ((binding_type = 'Port'::text) AND (port_id IS NOT NULL))))
);


ALTER TABLE public.bindings OWNER TO postgres;

--
-- Name: credentials; Type: TABLE; Schema: public; Owner: postgres
--

CREATE TABLE public.credentials (
    id uuid NOT NULL,
    organization_id uuid NOT NULL,
    name text NOT NULL,
    credential_type jsonb NOT NULL,
    created_at timestamp with time zone DEFAULT now() NOT NULL,
    updated_at timestamp with time zone DEFAULT now() NOT NULL,
    daemon_os text,
    description text,
    login_credential_id uuid,
    source jsonb DEFAULT '{"type": "Manual"}'::jsonb NOT NULL
);


ALTER TABLE public.credentials OWNER TO postgres;

--
-- Name: daemon_interfaced_subnets; Type: TABLE; Schema: public; Owner: postgres
--

CREATE TABLE public.daemon_interfaced_subnets (
    daemon_id uuid NOT NULL,
    subnet_id uuid NOT NULL
);


ALTER TABLE public.daemon_interfaced_subnets OWNER TO postgres;

--
-- Name: daemons; Type: TABLE; Schema: public; Owner: postgres
--

CREATE TABLE public.daemons (
    id uuid NOT NULL,
    site_id uuid NOT NULL,
    host_id uuid NOT NULL,
    created_at timestamp with time zone NOT NULL,
    last_seen timestamp with time zone,
    updated_at timestamp with time zone DEFAULT now() NOT NULL,
    mode text DEFAULT '"Push"'::text,
    url text NOT NULL,
    name text,
    version text,
    user_id uuid NOT NULL,
    api_key_id uuid,
    is_unreachable boolean DEFAULT false NOT NULL,
    standby boolean DEFAULT false NOT NULL,
    standby_cleared_at timestamp with time zone,
    os text,
    install_report jsonb,
    listen_port integer
);


ALTER TABLE public.daemons OWNER TO postgres;

--
-- Name: dependencies; Type: TABLE; Schema: public; Owner: postgres
--

CREATE TABLE public.dependencies (
    id uuid NOT NULL,
    site_id uuid NOT NULL,
    name text NOT NULL,
    description text,
    created_at timestamp with time zone NOT NULL,
    updated_at timestamp with time zone NOT NULL,
    source jsonb NOT NULL,
    color text NOT NULL,
    edge_style text DEFAULT '"SmoothStep"'::text,
    dependency_type text NOT NULL,
    member_type text DEFAULT 'Bindings'::text NOT NULL,
    valid_from timestamp with time zone DEFAULT now() NOT NULL,
    valid_to timestamp with time zone,
    lineage_id uuid,
    snapshot_id uuid
);


ALTER TABLE public.dependencies OWNER TO postgres;

--
-- Name: dependency_members; Type: TABLE; Schema: public; Owner: postgres
--

CREATE TABLE public.dependency_members (
    id uuid DEFAULT gen_random_uuid() NOT NULL,
    dependency_id uuid NOT NULL,
    binding_id uuid,
    "position" integer NOT NULL,
    created_at timestamp with time zone DEFAULT now() NOT NULL,
    service_id uuid NOT NULL,
    valid_from timestamp with time zone DEFAULT now() NOT NULL,
    valid_to timestamp with time zone,
    lineage_id uuid,
    snapshot_id uuid
);


ALTER TABLE public.dependency_members OWNER TO postgres;

--
-- Name: discovery; Type: TABLE; Schema: public; Owner: postgres
--

CREATE TABLE public.discovery (
    id uuid NOT NULL,
    site_id uuid NOT NULL,
    daemon_id uuid NOT NULL,
    run_type jsonb NOT NULL,
    discovery_type jsonb NOT NULL,
    name text NOT NULL,
    created_at timestamp with time zone NOT NULL,
    updated_at timestamp with time zone NOT NULL,
    scan_count integer DEFAULT 0 NOT NULL,
    force_full_scan boolean DEFAULT false NOT NULL,
    integration_targets jsonb DEFAULT '[]'::jsonb NOT NULL
);


ALTER TABLE public.discovery OWNER TO postgres;

--
-- Name: discovery_subnets; Type: TABLE; Schema: public; Owner: postgres
--

CREATE TABLE public.discovery_subnets (
    discovery_id uuid NOT NULL,
    subnet_id uuid NOT NULL
);


ALTER TABLE public.discovery_subnets OWNER TO postgres;

--
-- Name: discovery_warnings; Type: TABLE; Schema: public; Owner: postgres
--

CREATE TABLE public.discovery_warnings (
    id uuid NOT NULL,
    discovery_id uuid NOT NULL,
    site_id uuid NOT NULL,
    code text NOT NULL,
    credential_id uuid,
    host_id uuid,
    remote_host_id uuid,
    subnet_id uuid,
    details jsonb NOT NULL,
    created_at timestamp with time zone DEFAULT now() NOT NULL
);


ALTER TABLE public.discovery_warnings OWNER TO postgres;

--
-- Name: entity_tags; Type: TABLE; Schema: public; Owner: postgres
--

CREATE TABLE public.entity_tags (
    id uuid DEFAULT gen_random_uuid() NOT NULL,
    entity_id uuid NOT NULL,
    entity_type character varying(50) NOT NULL,
    tag_id uuid NOT NULL,
    created_at timestamp with time zone DEFAULT now() NOT NULL,
    valid_from timestamp with time zone DEFAULT now() NOT NULL,
    valid_to timestamp with time zone,
    lineage_id uuid,
    snapshot_id uuid
);


ALTER TABLE public.entity_tags OWNER TO postgres;

--
-- Name: host_credentials; Type: TABLE; Schema: public; Owner: postgres
--

CREATE TABLE public.host_credentials (
    host_id uuid NOT NULL,
    credential_id uuid NOT NULL,
    ip_address_ids uuid[]
);


ALTER TABLE public.host_credentials OWNER TO postgres;

--
-- Name: hosts; Type: TABLE; Schema: public; Owner: postgres
--

CREATE TABLE public.hosts (
    id uuid NOT NULL,
    site_id uuid NOT NULL,
    name text NOT NULL,
    hostname text,
    description text,
    source jsonb NOT NULL,
    virtualization_metadata jsonb,
    created_at timestamp with time zone NOT NULL,
    updated_at timestamp with time zone NOT NULL,
    sys_descr text,
    sys_object_id text,
    sys_location text,
    sys_contact text,
    management_url text,
    chassis_id text,
    manufacturer text,
    model text,
    serial_number text,
    sys_name text,
    valid_from timestamp with time zone DEFAULT now() NOT NULL,
    valid_to timestamp with time zone,
    lineage_id uuid,
    last_seen_at timestamp with time zone DEFAULT now() NOT NULL,
    last_discovery_id uuid,
    first_discovery_id uuid,
    snapshot_id uuid,
    virtualization_service_id uuid,
    firmware_revision text,
    sys_descr_source jsonb DEFAULT '"Unspecified"'::jsonb NOT NULL,
    sys_object_id_source jsonb DEFAULT '"Unspecified"'::jsonb NOT NULL,
    sys_location_source jsonb DEFAULT '"Unspecified"'::jsonb NOT NULL,
    sys_contact_source jsonb DEFAULT '"Unspecified"'::jsonb NOT NULL,
    management_url_source jsonb DEFAULT '"Unspecified"'::jsonb NOT NULL,
    chassis_id_source jsonb DEFAULT '"Unspecified"'::jsonb NOT NULL,
    sys_name_source jsonb DEFAULT '"Unspecified"'::jsonb NOT NULL,
    manufacturer_source jsonb DEFAULT '"Unspecified"'::jsonb NOT NULL,
    model_source jsonb DEFAULT '"Unspecified"'::jsonb NOT NULL,
    serial_number_source jsonb DEFAULT '"Unspecified"'::jsonb NOT NULL,
    firmware_revision_source jsonb DEFAULT '"Unspecified"'::jsonb NOT NULL,
    name_source jsonb DEFAULT '"Manual"'::jsonb NOT NULL,
    software_revision text,
    software_revision_source jsonb DEFAULT '"Unspecified"'::jsonb NOT NULL,
    hostname_source jsonb DEFAULT '"Unspecified"'::jsonb NOT NULL,
    os jsonb,
    os_source jsonb DEFAULT '"Unspecified"'::jsonb NOT NULL,
    virtualization_interface_id uuid,
    asset_tag text,
    asset_tag_source jsonb DEFAULT '"Unspecified"'::jsonb NOT NULL,
    matched_device_type text,
    matched_device_type_source jsonb DEFAULT '"Unspecified"'::jsonb NOT NULL,
    dismissed_at timestamp with time zone,
    spanning_tree jsonb,
    spanning_tree_source jsonb DEFAULT '"Unspecified"'::jsonb NOT NULL
);


ALTER TABLE public.hosts OWNER TO postgres;

--
-- Name: COLUMN hosts.sys_descr; Type: COMMENT; Schema: public; Owner: postgres
--

COMMENT ON COLUMN public.hosts.sys_descr IS 'SNMP sysDescr.0 - full system description';


--
-- Name: COLUMN hosts.sys_object_id; Type: COMMENT; Schema: public; Owner: postgres
--

COMMENT ON COLUMN public.hosts.sys_object_id IS 'SNMP sysObjectID.0 - vendor OID for device identification';


--
-- Name: COLUMN hosts.sys_location; Type: COMMENT; Schema: public; Owner: postgres
--

COMMENT ON COLUMN public.hosts.sys_location IS 'SNMP sysLocation.0 - physical location';


--
-- Name: COLUMN hosts.sys_contact; Type: COMMENT; Schema: public; Owner: postgres
--

COMMENT ON COLUMN public.hosts.sys_contact IS 'SNMP sysContact.0 - admin contact info';


--
-- Name: COLUMN hosts.management_url; Type: COMMENT; Schema: public; Owner: postgres
--

COMMENT ON COLUMN public.hosts.management_url IS 'URL for device management interface (manual or discovered)';


--
-- Name: COLUMN hosts.chassis_id; Type: COMMENT; Schema: public; Owner: postgres
--

COMMENT ON COLUMN public.hosts.chassis_id IS 'LLDP lldpLocChassisId - globally unique device identifier for deduplication';


--
-- Name: interface_neighbor_candidates; Type: TABLE; Schema: public; Owner: postgres
--

CREATE TABLE public.interface_neighbor_candidates (
    id uuid NOT NULL,
    site_id uuid NOT NULL,
    interface_id uuid NOT NULL,
    lldp_chassis_id jsonb,
    lldp_port_id jsonb,
    lldp_sys_name text,
    lldp_port_desc text,
    lldp_mgmt_addr inet,
    lldp_sys_desc text,
    cdp_device_id text,
    cdp_port_id text,
    cdp_platform text,
    cdp_address inet,
    created_at timestamp with time zone DEFAULT now() NOT NULL,
    evidence_source jsonb DEFAULT '"Unspecified"'::jsonb NOT NULL
);


ALTER TABLE public.interface_neighbor_candidates OWNER TO postgres;

--
-- Name: interface_neighbor_hosts; Type: TABLE; Schema: public; Owner: postgres
--

CREATE TABLE public.interface_neighbor_hosts (
    id uuid NOT NULL,
    site_id uuid NOT NULL,
    interface_id uuid NOT NULL,
    neighbor_host_id uuid NOT NULL,
    neighbor_seen_at timestamp with time zone,
    created_at timestamp with time zone DEFAULT now() NOT NULL,
    updated_at timestamp with time zone DEFAULT now() NOT NULL,
    valid_from timestamp with time zone DEFAULT now() NOT NULL,
    valid_to timestamp with time zone,
    lineage_id uuid,
    last_seen_at timestamp with time zone DEFAULT now() NOT NULL,
    last_discovery_id uuid,
    first_discovery_id uuid,
    snapshot_id uuid,
    source jsonb DEFAULT '"Unspecified"'::jsonb NOT NULL
);


ALTER TABLE public.interface_neighbor_hosts OWNER TO postgres;

--
-- Name: interface_neighbor_interfaces; Type: TABLE; Schema: public; Owner: postgres
--

CREATE TABLE public.interface_neighbor_interfaces (
    id uuid NOT NULL,
    site_id uuid NOT NULL,
    interface_id uuid NOT NULL,
    neighbor_interface_id uuid NOT NULL,
    neighbor_seen_at timestamp with time zone,
    created_at timestamp with time zone DEFAULT now() NOT NULL,
    updated_at timestamp with time zone DEFAULT now() NOT NULL,
    valid_from timestamp with time zone DEFAULT now() NOT NULL,
    valid_to timestamp with time zone,
    lineage_id uuid,
    last_seen_at timestamp with time zone DEFAULT now() NOT NULL,
    last_discovery_id uuid,
    first_discovery_id uuid,
    snapshot_id uuid,
    source jsonb DEFAULT '"Unspecified"'::jsonb NOT NULL
);


ALTER TABLE public.interface_neighbor_interfaces OWNER TO postgres;

--
-- Name: interfaces; Type: TABLE; Schema: public; Owner: postgres
--

CREATE TABLE public.interfaces (
    id uuid NOT NULL,
    host_id uuid NOT NULL,
    site_id uuid NOT NULL,
    created_at timestamp with time zone DEFAULT now() NOT NULL,
    updated_at timestamp with time zone DEFAULT now() NOT NULL,
    if_index integer,
    if_descr text,
    if_alias text,
    if_type integer,
    speed_bps bigint,
    admin_status integer,
    oper_status integer,
    mac_address macaddr,
    ip_address_id uuid,
    if_name text,
    fdb_macs jsonb,
    native_vlan_id uuid,
    vlan_ids jsonb,
    valid_from timestamp with time zone DEFAULT now() NOT NULL,
    valid_to timestamp with time zone,
    lineage_id uuid,
    last_seen_at timestamp with time zone DEFAULT now() NOT NULL,
    last_discovery_id uuid,
    first_discovery_id uuid,
    snapshot_id uuid,
    mac_address_source jsonb DEFAULT '"Unspecified"'::jsonb NOT NULL,
    ip_configured boolean DEFAULT false NOT NULL,
    interface_source jsonb DEFAULT '"Unspecified"'::jsonb NOT NULL,
    fdb_macs_source jsonb DEFAULT '"Unspecified"'::jsonb NOT NULL,
    vlan_membership_source jsonb DEFAULT '"Unspecified"'::jsonb NOT NULL
);


ALTER TABLE public.interfaces OWNER TO postgres;

--
-- Name: TABLE interfaces; Type: COMMENT; Schema: public; Owner: postgres
--

COMMENT ON TABLE public.interfaces IS 'SNMP ifTable entries - physical/logical interfaces on network devices';


--
-- Name: COLUMN interfaces.if_index; Type: COMMENT; Schema: public; Owner: postgres
--

COMMENT ON COLUMN public.interfaces.if_index IS 'SNMP ifIndex - stable identifier within device';


--
-- Name: COLUMN interfaces.if_descr; Type: COMMENT; Schema: public; Owner: postgres
--

COMMENT ON COLUMN public.interfaces.if_descr IS 'SNMP ifDescr - interface description (e.g., GigabitEthernet0/1)';


--
-- Name: COLUMN interfaces.if_alias; Type: COMMENT; Schema: public; Owner: postgres
--

COMMENT ON COLUMN public.interfaces.if_alias IS 'SNMP ifAlias - user-configured description';


--
-- Name: COLUMN interfaces.if_type; Type: COMMENT; Schema: public; Owner: postgres
--

COMMENT ON COLUMN public.interfaces.if_type IS 'SNMP ifType - IANAifType integer (6=ethernet, 24=loopback, etc.)';


--
-- Name: COLUMN interfaces.speed_bps; Type: COMMENT; Schema: public; Owner: postgres
--

COMMENT ON COLUMN public.interfaces.speed_bps IS 'Interface speed from ifSpeed/ifHighSpeed in bits per second';


--
-- Name: COLUMN interfaces.admin_status; Type: COMMENT; Schema: public; Owner: postgres
--

COMMENT ON COLUMN public.interfaces.admin_status IS 'SNMP ifAdminStatus: 1=up, 2=down, 3=testing';


--
-- Name: COLUMN interfaces.oper_status; Type: COMMENT; Schema: public; Owner: postgres
--

COMMENT ON COLUMN public.interfaces.oper_status IS 'SNMP ifOperStatus: 1=up, 2=down, 3=testing, 4=unknown, 5=dormant, 6=notPresent, 7=lowerLayerDown';


--
-- Name: COLUMN interfaces.ip_address_id; Type: COMMENT; Schema: public; Owner: postgres
--

COMMENT ON COLUMN public.interfaces.ip_address_id IS 'FK to Interface entity when this ifEntry has an IP address (must be on same host)';


--
-- Name: invites; Type: TABLE; Schema: public; Owner: postgres
--

CREATE TABLE public.invites (
    id uuid NOT NULL,
    organization_id uuid NOT NULL,
    permissions text NOT NULL,
    url text NOT NULL,
    created_by uuid NOT NULL,
    created_at timestamp with time zone NOT NULL,
    updated_at timestamp with time zone NOT NULL,
    expires_at timestamp with time zone NOT NULL,
    send_to text
);


ALTER TABLE public.invites OWNER TO postgres;

--
-- Name: ip_addresses; Type: TABLE; Schema: public; Owner: postgres
--

CREATE TABLE public.ip_addresses (
    id uuid NOT NULL,
    site_id uuid NOT NULL,
    host_id uuid NOT NULL,
    subnet_id uuid NOT NULL,
    ip_address inet NOT NULL,
    mac_address macaddr,
    name text,
    "position" integer DEFAULT 0 NOT NULL,
    created_at timestamp with time zone DEFAULT now() NOT NULL,
    updated_at timestamp with time zone DEFAULT now() NOT NULL,
    valid_from timestamp with time zone DEFAULT now() NOT NULL,
    valid_to timestamp with time zone,
    lineage_id uuid,
    last_seen_at timestamp with time zone DEFAULT now() NOT NULL,
    last_discovery_id uuid,
    first_discovery_id uuid,
    snapshot_id uuid,
    mac_address_source jsonb DEFAULT '"Unspecified"'::jsonb NOT NULL,
    ip_address_source jsonb DEFAULT '"Unspecified"'::jsonb NOT NULL
);


ALTER TABLE public.ip_addresses OWNER TO postgres;

--
-- Name: TABLE ip_addresses; Type: COMMENT; Schema: public; Owner: postgres
--

COMMENT ON TABLE public.ip_addresses IS 'IP addresses assigned to hosts on subnets';


--
-- Name: organizations; Type: TABLE; Schema: public; Owner: postgres
--

CREATE TABLE public.organizations (
    id uuid DEFAULT gen_random_uuid() NOT NULL,
    name text NOT NULL,
    stripe_customer_id text,
    plan jsonb NOT NULL,
    plan_status text,
    created_at timestamp with time zone DEFAULT now() NOT NULL,
    updated_at timestamp with time zone DEFAULT now() NOT NULL,
    has_payment_method boolean DEFAULT false NOT NULL,
    trial_end_date timestamp with time zone,
    use_case text,
    last_paused_at timestamp with time zone,
    trial_extended_used boolean DEFAULT false NOT NULL,
    last_downgrade_at timestamp with time zone,
    last_downgrade_from_plan jsonb,
    last_discount_at timestamp with time zone,
    discount_save_offer_percent_off bigint,
    discount_save_offer_active_until timestamp with time zone,
    next_renewal_at timestamp with time zone,
    notifications jsonb DEFAULT '{}'::jsonb NOT NULL,
    license_paid_through timestamp with time zone,
    license_checkin_at timestamp with time zone,
    license_key_version bigint DEFAULT 0 NOT NULL,
    license_entitlement text,
    license_entitlement_at timestamp with time zone,
    license_key_issued_at timestamp with time zone,
    license_key_type text,
    bills_by_invoice boolean DEFAULT false NOT NULL,
    license_server_version text,
    setup jsonb DEFAULT '[]'::jsonb NOT NULL,
    use_case_other text,
    intents text[],
    intent_other text,
    license_unpaid_from timestamp with time zone
);


ALTER TABLE public.organizations OWNER TO postgres;

--
-- Name: TABLE organizations; Type: COMMENT; Schema: public; Owner: postgres
--

COMMENT ON TABLE public.organizations IS 'Organizations that own sites and have Stripe subscriptions';


--
-- Name: COLUMN organizations.plan; Type: COMMENT; Schema: public; Owner: postgres
--

COMMENT ON COLUMN public.organizations.plan IS 'The current billing plan for the organization (e.g., Community, Pro)';


--
-- Name: ports; Type: TABLE; Schema: public; Owner: postgres
--

CREATE TABLE public.ports (
    id uuid NOT NULL,
    site_id uuid NOT NULL,
    host_id uuid NOT NULL,
    port_number integer NOT NULL,
    protocol text NOT NULL,
    port_type text NOT NULL,
    created_at timestamp with time zone DEFAULT now() NOT NULL,
    updated_at timestamp with time zone DEFAULT now() NOT NULL,
    valid_from timestamp with time zone DEFAULT now() NOT NULL,
    valid_to timestamp with time zone,
    lineage_id uuid,
    last_seen_at timestamp with time zone DEFAULT now() NOT NULL,
    last_discovery_id uuid,
    first_discovery_id uuid,
    snapshot_id uuid,
    port_source jsonb DEFAULT '"Unspecified"'::jsonb NOT NULL,
    CONSTRAINT ports_port_number_check CHECK (((port_number >= 0) AND (port_number <= 65535))),
    CONSTRAINT ports_protocol_check CHECK ((protocol = ANY (ARRAY['Tcp'::text, 'Udp'::text])))
);


ALTER TABLE public.ports OWNER TO postgres;

--
-- Name: release_announcements; Type: TABLE; Schema: public; Owner: postgres
--

CREATE TABLE public.release_announcements (
    id uuid NOT NULL,
    version text NOT NULL,
    email_sent_at timestamp with time zone,
    created_at timestamp with time zone DEFAULT now() NOT NULL,
    updated_at timestamp with time zone DEFAULT now() NOT NULL
);


ALTER TABLE public.release_announcements OWNER TO postgres;

--
-- Name: server_instance; Type: TABLE; Schema: public; Owner: postgres
--

CREATE TABLE public.server_instance (
    id uuid NOT NULL,
    created_at timestamp with time zone DEFAULT now() NOT NULL,
    updated_at timestamp with time zone DEFAULT now() NOT NULL,
    last_request_origin text,
    last_request_origin_at timestamp with time zone,
    forwarded_header_seen_at timestamp with time zone,
    email_last_error text,
    email_last_error_at timestamp with time zone
);


ALTER TABLE public.server_instance OWNER TO postgres;

--
-- Name: servers; Type: TABLE; Schema: public; Owner: postgres
--

CREATE TABLE public.servers (
    id uuid NOT NULL,
    organization_id uuid NOT NULL,
    instance_id uuid,
    server_version text,
    last_seen_ip inet,
    non_production boolean,
    first_seen_at timestamp with time zone,
    last_seen_at timestamp with time zone,
    active_since timestamp with time zone,
    created_at timestamp with time zone DEFAULT now() NOT NULL,
    updated_at timestamp with time zone DEFAULT now() NOT NULL,
    entitlement_expires_at timestamp with time zone,
    key_type text DEFAULT 'online'::text NOT NULL,
    name text,
    confirmed_running boolean DEFAULT false NOT NULL,
    install_settings jsonb,
    install_report jsonb
);


ALTER TABLE public.servers OWNER TO postgres;

--
-- Name: services; Type: TABLE; Schema: public; Owner: postgres
--

CREATE TABLE public.services (
    id uuid NOT NULL,
    site_id uuid NOT NULL,
    created_at timestamp with time zone NOT NULL,
    updated_at timestamp with time zone NOT NULL,
    name text NOT NULL,
    host_id uuid NOT NULL,
    service_definition text NOT NULL,
    virtualization_metadata jsonb,
    source jsonb NOT NULL,
    "position" integer DEFAULT 0 NOT NULL,
    valid_from timestamp with time zone DEFAULT now() NOT NULL,
    valid_to timestamp with time zone,
    lineage_id uuid,
    last_seen_at timestamp with time zone DEFAULT now() NOT NULL,
    last_discovery_id uuid,
    first_discovery_id uuid,
    snapshot_id uuid,
    virtualization_service_id uuid,
    detected_definition text
);


ALTER TABLE public.services OWNER TO postgres;

--
-- Name: shares; Type: TABLE; Schema: public; Owner: postgres
--

CREATE TABLE public.shares (
    id uuid DEFAULT gen_random_uuid() NOT NULL,
    topology_id uuid NOT NULL,
    site_id uuid NOT NULL,
    created_by uuid NOT NULL,
    name text NOT NULL,
    is_enabled boolean DEFAULT true NOT NULL,
    expires_at timestamp with time zone,
    password_hash text,
    allowed_domains text[],
    options jsonb NOT NULL,
    created_at timestamp with time zone DEFAULT now() NOT NULL,
    updated_at timestamp with time zone DEFAULT now() NOT NULL,
    enabled_views jsonb
);


ALTER TABLE public.shares OWNER TO postgres;

--
-- Name: site_assignments; Type: TABLE; Schema: public; Owner: postgres
--

CREATE TABLE public.site_assignments (
    id uuid DEFAULT gen_random_uuid() NOT NULL,
    organization_id uuid NOT NULL,
    user_id uuid,
    api_key_id uuid,
    invite_id uuid,
    role text NOT NULL,
    site_id uuid,
    created_at timestamp with time zone DEFAULT now() NOT NULL,
    CONSTRAINT site_assignments_one_principal CHECK ((num_nonnulls(user_id, api_key_id, invite_id) = 1)),
    CONSTRAINT site_assignments_role_check CHECK ((role = ANY (ARRAY['Admin'::text, 'Member'::text, 'Viewer'::text])))
);


ALTER TABLE public.site_assignments OWNER TO postgres;

--
-- Name: site_credentials; Type: TABLE; Schema: public; Owner: postgres
--

CREATE TABLE public.site_credentials (
    site_id uuid NOT NULL,
    credential_id uuid NOT NULL
);


ALTER TABLE public.site_credentials OWNER TO postgres;

--
-- Name: sites; Type: TABLE; Schema: public; Owner: postgres
--

CREATE TABLE public.sites (
    id uuid NOT NULL,
    name text NOT NULL,
    created_at timestamp with time zone NOT NULL,
    updated_at timestamp with time zone NOT NULL,
    organization_id uuid NOT NULL,
    stale_after_hours bigint
);


ALTER TABLE public.sites OWNER TO postgres;

--
-- Name: COLUMN sites.organization_id; Type: COMMENT; Schema: public; Owner: postgres
--

COMMENT ON COLUMN public.sites.organization_id IS 'The organization that owns and pays for this site';


--
-- Name: snapshots; Type: TABLE; Schema: public; Owner: postgres
--

CREATE TABLE public.snapshots (
    id uuid NOT NULL,
    site_id uuid NOT NULL,
    taken_at timestamp with time zone NOT NULL,
    created_by_user_id uuid,
    created_at timestamp with time zone DEFAULT now() NOT NULL,
    updated_at timestamp with time zone DEFAULT now() NOT NULL
);


ALTER TABLE public.snapshots OWNER TO postgres;

--
-- Name: subnet_vlans; Type: TABLE; Schema: public; Owner: postgres
--

CREATE TABLE public.subnet_vlans (
    id uuid NOT NULL,
    subnet_id uuid NOT NULL,
    vlan_id uuid NOT NULL,
    created_at timestamp with time zone NOT NULL,
    valid_from timestamp with time zone DEFAULT now() NOT NULL,
    valid_to timestamp with time zone,
    lineage_id uuid,
    snapshot_id uuid,
    source text DEFAULT 'Discovery'::text NOT NULL
);


ALTER TABLE public.subnet_vlans OWNER TO postgres;

--
-- Name: subnets; Type: TABLE; Schema: public; Owner: postgres
--

CREATE TABLE public.subnets (
    id uuid NOT NULL,
    site_id uuid NOT NULL,
    created_at timestamp with time zone NOT NULL,
    updated_at timestamp with time zone NOT NULL,
    cidr text NOT NULL,
    name text NOT NULL,
    description text,
    subnet_type text NOT NULL,
    source jsonb NOT NULL,
    valid_from timestamp with time zone DEFAULT now() NOT NULL,
    valid_to timestamp with time zone,
    lineage_id uuid,
    last_seen_at timestamp with time zone DEFAULT now() NOT NULL,
    last_discovery_id uuid,
    first_discovery_id uuid,
    snapshot_id uuid,
    virtualization_service_id uuid,
    cidr_source jsonb DEFAULT '"Unspecified"'::jsonb NOT NULL,
    name_source jsonb DEFAULT '"Unspecified"'::jsonb NOT NULL,
    subnet_type_source jsonb DEFAULT '"Unspecified"'::jsonb NOT NULL
);


ALTER TABLE public.subnets OWNER TO postgres;

--
-- Name: tag_groups; Type: TABLE; Schema: public; Owner: postgres
--

CREATE TABLE public.tag_groups (
    id uuid NOT NULL,
    organization_id uuid NOT NULL,
    name text NOT NULL,
    description text,
    group_type text NOT NULL,
    entity_types text[],
    ordered boolean DEFAULT true NOT NULL,
    created_at timestamp with time zone DEFAULT now() NOT NULL,
    updated_at timestamp with time zone DEFAULT now() NOT NULL
);


ALTER TABLE public.tag_groups OWNER TO postgres;

--
-- Name: tags; Type: TABLE; Schema: public; Owner: postgres
--

CREATE TABLE public.tags (
    id uuid NOT NULL,
    organization_id uuid NOT NULL,
    name text NOT NULL,
    description text,
    created_at timestamp with time zone NOT NULL,
    updated_at timestamp with time zone NOT NULL,
    color text NOT NULL,
    valid_from timestamp with time zone DEFAULT now() NOT NULL,
    valid_to timestamp with time zone,
    lineage_id uuid,
    snapshot_id uuid,
    icon text,
    tag_group_id uuid,
    "position" integer,
    source jsonb DEFAULT '{"type": "Manual"}'::jsonb NOT NULL
);


ALTER TABLE public.tags OWNER TO postgres;

--
-- Name: terms_acceptances; Type: TABLE; Schema: public; Owner: postgres
--

CREATE TABLE public.terms_acceptances (
    id uuid NOT NULL,
    created_at timestamp with time zone NOT NULL,
    user_id uuid,
    organization_id uuid,
    email text NOT NULL,
    organization_name text NOT NULL,
    terms_version date NOT NULL,
    ip_address inet NOT NULL,
    method text NOT NULL,
    oidc_provider text,
    user_deleted_at timestamp with time zone,
    CONSTRAINT terms_acceptances_method_check CHECK ((method = ANY (ARRAY['PasswordSignUp'::text, 'PasswordInviteSignUp'::text, 'OidcSignUp'::text, 'OidcInviteSignUp'::text, 'Reacceptance'::text]))),
    CONSTRAINT terms_acceptances_oidc_provider CHECK (((method = ANY (ARRAY['OidcSignUp'::text, 'OidcInviteSignUp'::text])) = (oidc_provider IS NOT NULL)))
);


ALTER TABLE public.terms_acceptances OWNER TO postgres;

--
-- Name: topologies; Type: TABLE; Schema: public; Owner: postgres
--

CREATE TABLE public.topologies (
    id uuid DEFAULT gen_random_uuid() NOT NULL,
    site_id uuid NOT NULL,
    options jsonb NOT NULL,
    created_at timestamp with time zone DEFAULT now() NOT NULL,
    updated_at timestamp with time zone DEFAULT now() NOT NULL
);


ALTER TABLE public.topologies OWNER TO postgres;

--
-- Name: user_api_keys; Type: TABLE; Schema: public; Owner: postgres
--

CREATE TABLE public.user_api_keys (
    id uuid DEFAULT gen_random_uuid() NOT NULL,
    key text NOT NULL,
    user_id uuid NOT NULL,
    organization_id uuid NOT NULL,
    permissions text DEFAULT 'Viewer'::text NOT NULL,
    name text NOT NULL,
    created_at timestamp with time zone DEFAULT now() NOT NULL,
    updated_at timestamp with time zone DEFAULT now() NOT NULL,
    last_used timestamp with time zone,
    expires_at timestamp with time zone,
    is_enabled boolean DEFAULT true NOT NULL,
    key_type text DEFAULT 'User'::text NOT NULL
);


ALTER TABLE public.user_api_keys OWNER TO postgres;

--
-- Name: users; Type: TABLE; Schema: public; Owner: postgres
--

CREATE TABLE public.users (
    id uuid NOT NULL,
    created_at timestamp with time zone NOT NULL,
    updated_at timestamp with time zone NOT NULL,
    password_hash text,
    oidc_provider text,
    oidc_subject text,
    oidc_linked_at timestamp with time zone,
    email text NOT NULL,
    organization_id uuid NOT NULL,
    permissions text DEFAULT 'Member'::text NOT NULL,
    tags uuid[] DEFAULT '{}'::uuid[] NOT NULL,
    terms_accepted_at timestamp with time zone,
    email_verified boolean DEFAULT false NOT NULL,
    email_verification_token text,
    email_verification_expires timestamp with time zone,
    password_reset_token text,
    password_reset_expires timestamp with time zone,
    pending_email text,
    email_settings jsonb DEFAULT '{"discovery_digest": true}'::jsonb NOT NULL,
    session_epoch bigint DEFAULT 0 NOT NULL,
    display_settings jsonb DEFAULT '{}'::jsonb NOT NULL,
    email_unsubscribe_token uuid,
    release_notes_seen_version text,
    terms_notice_version date,
    last_login_at timestamp with time zone DEFAULT now() NOT NULL
);


ALTER TABLE public.users OWNER TO postgres;

--
-- Name: COLUMN users.organization_id; Type: COMMENT; Schema: public; Owner: postgres
--

COMMENT ON COLUMN public.users.organization_id IS 'The single organization this user belongs to';


--
-- Name: COLUMN users.permissions; Type: COMMENT; Schema: public; Owner: postgres
--

COMMENT ON COLUMN public.users.permissions IS 'User role within their organization: Owner, Member, Viewer';


--
-- Name: vlans; Type: TABLE; Schema: public; Owner: postgres
--

CREATE TABLE public.vlans (
    id uuid NOT NULL,
    vlan_number smallint NOT NULL,
    name text NOT NULL,
    description text,
    site_id uuid NOT NULL,
    source jsonb DEFAULT '"Manual"'::jsonb NOT NULL,
    created_at timestamp with time zone NOT NULL,
    updated_at timestamp with time zone NOT NULL,
    valid_from timestamp with time zone DEFAULT now() NOT NULL,
    valid_to timestamp with time zone,
    lineage_id uuid,
    last_seen_at timestamp with time zone DEFAULT now() NOT NULL,
    last_discovery_id uuid,
    first_discovery_id uuid,
    snapshot_id uuid,
    name_source jsonb DEFAULT '"Unspecified"'::jsonb NOT NULL
);


ALTER TABLE public.vlans OWNER TO postgres;

--
-- Name: session; Type: TABLE; Schema: tower_sessions; Owner: postgres
--

CREATE TABLE tower_sessions.session (
    id text NOT NULL,
    data bytea NOT NULL,
    expiry_date timestamp with time zone NOT NULL
);


ALTER TABLE tower_sessions.session OWNER TO postgres;

--
-- Data for Name: _sqlx_migrations; Type: TABLE DATA; Schema: public; Owner: postgres
--

COPY public._sqlx_migrations (version, description, installed_on, success, checksum, execution_time) FROM stdin;
20251006215000	users	2026-12-25 19:42:07.365612+00	t	\\x4f13ce14ff67ef0b7145987c7b22b588745bf9fbb7b673450c26a0f2f9a36ef8ca980e456c8d77cfb1b2d7a4577a64d7	-1
20251006215100	networks	2026-12-25 19:42:07.369643+00	t	\\xeaa5a07a262709f64f0c59f31e25519580c79e2d1a523ce72736848946a34b17dd9adc7498eaf90551af6b7ec6d4e0e3	-1
20251006215151	create_hosts	2026-12-25 19:42:07.373478+00	t	\\x6ec7487074c0724932d21df4cf1ed66645313cf62c159a7179e39cbc261bcb81a24f7933a0e3cf58504f2a90fc5c1962	-1
20251006215155	create_subnets	2026-12-25 19:42:07.377716+00	t	\\xefb5b25742bd5f4489b67351d9f2494a95f307428c911fd8c5f475bfb03926347bdc269bbd048d2ddb06336945b27926	-1
20251006215201	create_groups	2026-12-25 19:42:07.381872+00	t	\\x0a7032bf4d33a0baf020e905da865cde240e2a09dda2f62aa535b2c5d4b26b20be30a3286f1b5192bd94cd4a5dbb5bcd	-1
20251006215204	create_daemons	2026-12-25 19:42:07.386575+00	t	\\xcfea93403b1f9cf9aac374711d4ac72d8a223e3c38a1d2a06d9edb5f94e8a557debac3668271f8176368eadc5105349f	-1
20251006215212	create_services	2026-12-25 19:42:07.391634+00	t	\\xd5b07f82fc7c9da2782a364d46078d7d16b5c08df70cfbf02edcfe9b1b24ab6024ad159292aeea455f15cfd1f4740c1d	-1
20251029193448	user-auth	2026-12-25 19:42:07.39569+00	t	\\xfde8161a8db89d51eeade7517d90a41d560f19645620f2298f78f116219a09728b18e91251ae31e46a47f6942d5a9032	-1
20251030044828	daemon_api	2026-12-25 19:42:07.397678+00	t	\\x181eb3541f51ef5b038b2064660370775d1b364547a214a20dde9c9d4bb95a1c273cd4525ef29e61fa65a3eb4fee0400	-1
20251030170438	host-hide	2026-12-25 19:42:07.399309+00	t	\\x87c6fda7f8456bf610a78e8e98803158caa0e12857c5bab466a5bb0004d41b449004a68e728ca13f17e051f662a15454	-1
20251102224919	create_discovery	2026-12-25 19:42:07.408147+00	t	\\xb32a04abb891aba48f92a059fae7341442355ca8e4af5d109e28e2a4f79ee8e11b2a8f40453b7f6725c2dd6487f26573	-1
20251106235621	normalize-daemon-cols	2026-12-25 19:42:07.410502+00	t	\\x5b137118d506e2708097c432358bf909265b3cf3bacd662b02e2c81ba589a9e0100631c7801cffd9c57bb10a6674fb3b	-1
20251107034459	api_keys	2026-12-25 19:42:07.417269+00	t	\\x3133ec043c0c6e25b6e55f7da84cae52b2a72488116938a2c669c8512c2efe72a74029912bcba1f2a2a0a8b59ef01dde	-1
20251107222650	oidc-auth	2026-12-25 19:42:07.433318+00	t	\\xd349750e0298718cbcd98eaff6e152b3fb45c3d9d62d06eedeb26c75452e9ce1af65c3e52c9f2de4bd532939c2f31096	-1
20251110181948	orgs-billing	2026-12-25 19:42:07.443105+00	t	\\x5bbea7a2dfc9d00213bd66b473289ddd66694eff8a4f3eaab937c985b64c5f8c3ad2d64e960afbb03f335ac6766687aa	-1
20251113223656	group-enhancements	2026-12-25 19:42:07.444776+00	t	\\xbe0699486d85df2bd3edc1f0bf4f1f096d5b6c5070361702c4d203ec2bb640811be88bb1979cfe51b40805ad84d1de65	-1
20251117032720	daemon-mode	2026-12-25 19:42:07.446483+00	t	\\xdd0d899c24b73d70e9970e54b2c748d6b6b55c856ca0f8590fe990da49cc46c700b1ce13f57ff65abd6711f4bd8a6481	-1
20251118143058	set-default-plan	2026-12-25 19:42:07.44826+00	t	\\xd19142607aef84aac7cfb97d60d29bda764d26f513f2c72306734c03cec2651d23eee3ce6cacfd36ca52dbddc462f917	-1
20251118225043	save-topology	2026-12-25 19:42:07.456447+00	t	\\x011a594740c69d8d0f8b0149d49d1b53cfbf948b7866ebd84403394139cb66a44277803462846b06e762577adc3e61a3	-1
20251123232748	network-permissions	2026-12-25 19:42:07.459497+00	t	\\x161be7ae5721c06523d6488606f1a7b1f096193efa1183ecdd1c2c9a4a9f4cad4884e939018917314aaf261d9a3f97ae	-1
20251125001342	billing-updates	2026-12-25 19:42:07.46099+00	t	\\xa235d153d95aeb676e3310a52ccb69dfbd7ca36bba975d5bbca165ceeec7196da12119f23597ea5276c364f90f23db1e	-1
20251128035448	org-onboarding-status	2026-12-25 19:42:07.463044+00	t	\\x1d7a7e9bf23b5078250f31934d1bc47bbaf463ace887e7746af30946e843de41badfc2b213ed64912a18e07b297663d8	-1
20251129180942	nfs-consolidate	2026-12-25 19:42:07.464818+00	t	\\xb38f41d30699a475c2b967f8e43156f3b49bb10341bddbde01d9fb5ba805f6724685e27e53f7e49b6c8b59e29c74f98e	-1
20251206052641	discovery-progress	2026-12-25 19:42:07.466752+00	t	\\x9d433b7b8c58d0d5437a104497e5e214febb2d1441a3ad7c28512e7497ed14fb9458e0d4ff786962a59954cb30da1447	-1
20251206202200	plan-fix	2026-12-25 19:42:07.467925+00	t	\\x242f6699dbf485cf59a8d1b8cd9d7c43aeef635a9316be815a47e15238c5e4af88efaa0daf885be03572948dc0c9edac	-1
20251207061341	daemon-url	2026-12-25 19:42:07.470693+00	t	\\x01172455c4f2d0d57371d18ef66d2ab3b7a8525067ef8a86945c616982e6ce06f5ea1e1560a8f20dadcd5be2223e6df1	-1
20251210045929	tags	2026-12-25 19:42:07.479173+00	t	\\xe3dde83d39f8552b5afcdc1493cddfeffe077751bf55472032bc8b35fc8fc2a2caa3b55b4c2354ace7de03c3977982db	-1
20251210175035	terms	2026-12-25 19:42:07.480534+00	t	\\xe47f0cf7aba1bffa10798bede953da69fd4bfaebf9c75c76226507c558a3595c6bfc6ac8920d11398dbdf3b762769992	-1
20251213025048	hash-keys	2026-12-25 19:42:07.485408+00	t	\\xfc7cbb8ce61f0c225322297f7459dcbe362242b9001c06cb874b7f739cea7ae888d8f0cfaed6623bcbcb9ec54c8cd18b	-1
20251214050638	scanopy	2026-12-25 19:42:07.48716+00	t	\\x0108bb39832305f024126211710689adc48d973ff66e5e59ff49468389b75c1ff95d1fbbb7bdb50e33ec1333a1f29ea6	-1
20251215215724	topo-scanopy-fix	2026-12-25 19:42:07.488322+00	t	\\xed88a4b71b3c9b61d46322b5053362e5a25a9293cd3c420c9df9fcaeb3441254122b8a18f58c297f535c842b8a8b0a38	-1
20251217153736	category_rename	2026-12-25 19:42:07.490399+00	t	\\x03af7ec905e11a77e25038a3c272645da96014da7c50c585a25cea3f9a7579faba3ff45114a5e589d144c9550ba42421	-1
20251218053111	invite-persistence	2026-12-25 19:42:07.495246+00	t	\\x21d12f48b964acfd600f88e70ceb14abd9cf2a8a10db2eae2a6d8f44cf7d20749f93293631e6123e92b7c3c1793877c2	-1
20251219211216	create_shares	2026-12-25 19:42:07.501429+00	t	\\x036485debd3536f9e58ead728f461b925585911acf565970bf3b2ab295b12a2865606d6a56d334c5641dcd42adeb3d68	-1
20251220170928	permissions-cleanup	2026-12-25 19:42:07.50318+00	t	\\x632f7b6702b494301e0d36fd3b900686b1a7f9936aef8c084b5880f1152b8256a125566e2b5ac40216eaadd3c4c64a03	-1
20251220180000	commercial-to-community	2026-12-25 19:42:07.504331+00	t	\\x26fc298486c225f2f01271d611418377c403183ae51daf32fef104ec07c027f2017d138910c4fbfb5f49819a5f4194d6	-1
20251221010000	cleanup_subnet_type	2026-12-25 19:42:07.505639+00	t	\\xb521121f3fd3a10c0de816977ac2a2ffb6118f34f8474ffb9058722abc0dc4cf5cbec83bc6ee49e79a68e6b715087f40	-1
20251221020000	remove_host_target	2026-12-25 19:42:07.507145+00	t	\\x77b5f8872705676ca81a5704bd1eaee90b9a52b404bdaa27a23da2ffd4858d3e131680926a5a00ad2a0d7a24ba229046	-1
20251221030000	user_network_access	2026-12-25 19:42:07.513725+00	t	\\x5c23f5bb6b0b8ca699a17eee6730c4197a006ca21fecc79136a5e5697b9211a81b4cd08ceda70dace6a26408d021ff3a	-1
20251221040000	interfaces_table	2026-12-25 19:42:07.523322+00	t	\\xf7977b6f1e7e5108c614397d03a38c9bd9243fdc422575ec29610366a0c88f443de2132185878d8e291f06a50a8c3244	-1
20251221050000	ports_table	2026-12-25 19:42:07.532093+00	t	\\xdf72f9306b405be7be62c39003ef38408115e740b120f24e8c78b8e136574fff7965c52023b3bc476899613fa5f4fe35	-1
20251221060000	bindings_table	2026-12-25 19:42:07.541597+00	t	\\x933648a724bd179c7f47305e4080db85342d48712cde39374f0f88cde9d7eba8fe5fafba360937331e2a8178dec420c4	-1
20251221070000	group_bindings	2026-12-25 19:42:07.547629+00	t	\\x697475802f6c42e38deee6596f4ba786b09f7b7cd91742fbc5696dd0f9b3ddfce90dd905153f2b1a9e82f959f5a88302	-1
20251222020000	tag_cascade_delete	2026-12-25 19:42:07.549493+00	t	\\xabfb48c0da8522f5c8ea6d482eb5a5f4562ed41f6160a5915f0fd477c7dd0517aa84760ef99ab3a5db3e0f21b0c69b5f	-1
20251223232524	network_remove_default	2026-12-25 19:42:07.551037+00	t	\\x7099fe4e52405e46269d7ce364050da930b481e72484ad3c4772fd2911d2d505476d659fa9f400c63bc287512d033e18	-1
20251225100000	color_enum	2026-12-25 19:42:07.552698+00	t	\\x62cecd9d79a49835a3bea68a7959ab62aa0c1aaa7e2940dec6a7f8a714362df3649f0c1f9313672d9268295ed5a1cfa9	-1
20251227010000	topology_snapshot_migration	2026-12-25 19:42:07.556836+00	t	\\xc042591d254869c0e79c8b52a9ede680fd26f094e2c385f5f017e115f5e3f31ad155f4885d095344f2642ebb70755d54	-1
20251228010000	user_api_keys	2026-12-25 19:42:07.567102+00	t	\\xa41adb558a5b9d94a4e17af3f16839b83f7da072dbeac9251b12d8a84c7bec6df008009acf246468712a975bb36bb5f5	-1
20251230160000	daemon_version_and_maintainer	2026-12-25 19:42:07.569934+00	t	\\xafed3d9f00adb8c1b0896fb663af801926c218472a0a197f90ecdaa13305a78846a9e15af0043ec010328ba533fca68f	-1
20260103000000	service_position	2026-12-25 19:42:07.572215+00	t	\\x19d00e8c8b300d1c74d721931f4d771ec7bc4e06db0d6a78126e00785586fdc4bcff5b832eeae2fce0cb8d01e12a7fb5	-1
20260106000000	interface_mac_index	2026-12-25 19:42:07.574595+00	t	\\xa26248372a1e31af46a9c6fbdaef178982229e2ceeb90cc6a289d5764f87a38747294b3adf5f21276b5d171e42bdb6ac	-1
20260106204402	entity_tags_junction	2026-12-25 19:42:07.584261+00	t	\\xf73c604f9f0b8db065d990a861684b0dbd62c3ef9bead120c68431c933774de56491a53f021e79f09801680152f5a08a	-1
20260108033856	fix_entity_tags_json_format	2026-12-25 19:42:07.585984+00	t	\\x197eaa063d4f96dd0e897ad8fd96cc1ba9a54dda40a93a5c12eac14597e4dea4c806dd0a527736fb5807b7a8870d9916	-1
20260110000000	email_verification	2026-12-25 19:42:07.589635+00	t	\\xb8da8433f58ba4ce846b9fa0c2551795747a8473ad10266b19685504847458ea69d27a0ce430151cfb426f5f5fb6ac3a	-1
20260114145808	daemon_user_fk_set_null	2026-12-25 19:42:07.591244+00	t	\\x57b060be9fc314d7c5851c75661ca8269118feea6cf7ee9c61b147a0e117c4d39642cf0d1acdf7a723a9a76066c1b8ff	-1
20260116010000	snmp_credentials	2026-12-25 19:42:07.597059+00	t	\\x6f3971cf194d56883c61fa795406a8ab568307ed86544920d098b32a6a1ebb7effcb5ec38a70fdc9b617eff92d63d51e	-1
20260116020000	host_snmp_fields	2026-12-25 19:42:07.60106+00	t	\\xf2f088c13ab0dd34e1cb1e5327b0b4137440b0146e5ce1e78b8d2dfa05d9b5a12a328eeb807988453a8a43ad8a1c95ba	-1
20260116030000	if_entries	2026-12-25 19:42:07.612456+00	t	\\xa58391708f8b21901ab9250af528f638a6055462f70ffddfd7c451433aacdabd62825546fa8be108f23a3cae78b8ae28	-1
20260116100000	daemon_api_key_link	2026-12-25 19:42:07.6158+00	t	\\x41088aa314ab173344a6b416280721806b2f296a32a8d8cae58c7e5717f389fe599134ed03980ed97e4b7659e99c4f82	-1
20260131190000	add_hubspot_company_id	2026-12-25 19:42:07.61729+00	t	\\x4326f95f4954e176157c1c3e034074a3e5c44da4d60bbd7a9e4b6238c9ef52a30f8b38d3c887864b6e4c1163dc062beb	-1
20260201021238	fix_service_acronym_capitalization	2026-12-25 19:42:07.619122+00	t	\\x88b010ac8f0223d880ea6a730f11dc6d27fa5de9d8747de3431e46d59f1dbf2f72ae4a87c2e52c32152549f5c1f96bb2	-1
20260204004436	add_entity_tags_to_topology	2026-12-25 19:42:07.620733+00	t	\\x3eff1a1490e77065ec861ef1b9aad8c55de0170106a42720f7931b3929b179122b16e44390b2652771bf91bba32a7757	-1
20260205120000	billing_overhaul	2026-12-25 19:42:07.623038+00	t	\\xbf850cfa0c40a3c65f574efd15fd55a4b702296203d28077a09d1c22076fee8601f2b78345aef370ab9163657de767ab	-1
20260205183207	rename_hubspot_to_brevo	2026-12-25 19:42:07.624595+00	t	\\x4678a7d80215e5eafb5e80af0daa20e2868a3b4f2112e88cb1b2b9efc87d63de3fb96c133f359b224c658789ae4b0d13	-1
20260221120000	add_plan_limit_notifications	2026-12-25 19:42:07.626364+00	t	\\xef770dac07e1d80888832f33184dc46c1d3b8185b91c507cb404468d6ad8c29cacf455178801c67aa27b6a626d3ad82d	-1
20260222120000	add_pending_email	2026-12-25 19:42:07.627902+00	t	\\xddd220f7602c44548d56849c0a8d081ecd1da1383374a11e3e227c7d9becb73a49f5e5bb09ed65901c16df4c16e913e5	-1
20260301120000	add_if_name_to_if_entries	2026-12-25 19:42:07.629402+00	t	\\xc9fc0a2b77ecbf0e1d5ab292c4fe162a26113468c878dfd26a3c63d89c0ee1957ca328ecfe25c611867a0e73780f0cb6	-1
20260306002816	cleanup_standby	2026-12-25 19:42:07.630932+00	t	\\x01b0c236a8a4d0d97f0f633b18f8cbdb92b6d72063289989b90a1b7b6b303e65e0557eb09927b2580dcb7e8ee5966c75	-1
20260309120000	add_org_use_case	2026-12-25 19:42:07.632403+00	t	\\xdb8c8a2f0f9416ba3b687fc75453d7c12c50a6f386b4784d21bd6adfc4a4a7556c637c25cf116118402bbd12c0d5aafe	-1
20260313120000	snmp_extended_discovery	2026-12-25 19:42:07.634654+00	t	\\xc4e72539099de1b830d87a169bfbabba4b8fb378a3c4c4a1dfca698adf3e403d750040d784c26d9fa343be2908064c9d	-1
20260315120000	universal_credentials	2026-12-25 19:42:07.651598+00	t	\\x87dc6f39202e81d5555df78a9d056b143f11bd22e6d7f483065f605e242a360902c72c4d5a49717e7fcc24a366bb5ff5	-1
20260315120001	discovery_scan_settings	2026-12-25 19:42:07.653116+00	t	\\xe9da183fdd8e04e574f553f61f6f33efa046cdae38c846c8077b06c5260446fb4aa39da2449bda7f1d8cf3aa9f16e158	-1
20260315120002	backfill_org_created_milestone	2026-12-25 19:42:07.654283+00	t	\\x14f886a19773cd2263d86f88479be460d21f071d5212e3789c5c40b6415c293fc7d06c7b138351cc42108f89a14fe745	-1
20260316120000	fix_jsonb_null_if_entries	2026-12-25 19:42:07.656154+00	t	\\x65c358069710f7f86d6a3e257e658c2f241cc376433c3a0317b0ec9e1876a66f9738cb65c6ab1a5c197fe40d5aa2aa2b	-1
20260319120000	rename_snmp_to_snmpv2c	2026-12-25 19:42:07.65752+00	t	\\xdce5c9461f402e1672607078b2c571f0eb30b51d46f8e9414d8909efb40693f543e49e560cb7d703db274515043aa08e	-1
20260321120000	add_discovery_scan_count	2026-12-25 19:42:07.66012+00	t	\\x6c8201ab453a51632176d534c6604e0818e28a8a4a153e33e254f4dac0f9b67c9db394082cb663ff1b25941229cf96fc	-1
20260329120000	backfill_subnet_virtualization	2026-12-25 19:42:07.662692+00	t	\\xeac50ded27603dbb5e8773604a52143c9fa8654263e7dd12d3d128ce972c2feed84600e36b2e7a79525b58c44d2ad9d3	-1
20260402120000	rename_topology_node_types	2026-12-25 19:42:07.663883+00	t	\\xc4ba06868add823f83ff1948091bdfe17dbdde80bbec6fe2cf8da2b3689aeeebbe9e9de01b1292bff3c98a74d9e6279f	-1
20260403120000	topology_grouping_rules	2026-12-25 19:42:07.665728+00	t	\\x00799da1206d7c3b3c3db90b7d14437cc054ed2d7273020342e562c619a671e008ff4fdf0365170440b392956949e730	-1
20260405120000	rename_groups_to_dependencies	2026-12-25 19:42:07.673358+00	t	\\x9ce895b456366bf6e54316b22cabd2803aa542dd3733fffa680f0a3af5c4c55a612c5ee511371206921869b7f271c35b	-1
20260406120000	add_tag_is_application_group	2026-12-25 19:42:07.675016+00	t	\\xb7a71e5fdd96ca46c9c7577003309050a93bc53ad192ac5df78e7621f3ed64f07fb29b4658f17af55732cf6dfb7958c2	-1
20260406130000	add_vlans	2026-12-25 19:42:07.685559+00	t	\\x5b3e5d10578d90b5175e5718a28d7147a21b99af2fb3e0ed171d20ee8fd8838c290f648dafdd3b72ef60ff487f7f2494	-1
20260409000000	add_vlans_to_topologies	2026-12-25 19:42:07.687414+00	t	\\x5e0b9dc670580ceec3aa6eae005a39f98733fc27dc574b7f3922f4297813facd5d610af953dfec13e09d0b99eceb3865	-1
20260410000000	rename_interfaces_and_if_entries	2026-12-25 19:42:07.693332+00	t	\\x07f54a59869f458f41f45d75f250aee26b20a426f1ec29930606841770194d6aea0e9e6253a6375fbeebcf9b49121224	-1
20260414000000	add_share_enabled_views	2026-12-25 19:42:07.694848+00	t	\\xc56514355a5977c3242e728e7f5a2533e7b4a5cf8a7ce7757e412e51f1ad85e96d65c13ccd96d050be4a07799b9aef57	-1
20260415120000	rename_onboarding_first_group_created	2026-12-25 19:42:07.696224+00	t	\\x2c17035835d3ead105b76d98688c0b7bd328abdaf9f721d70d057c8afdf438819e93da56707deea5b469b81a7b84d5d7	-1
20260417000000	reindex_interfaces_identity	2026-12-25 19:42:07.700078+00	t	\\x10701e13bc3d838e2ec4a856555ebf338173792f220c405996d3c77e7987e9806798ca0328eb6259e4a62b7e05665b25	-1
20260418000000	add_standby_cleared_at_to_daemons	2026-12-25 19:42:07.701536+00	t	\\x547807de451d015a4ce1438796d5b95e2b98043c521015a21239f6778d10a8d3bf7d8b14e278e09aa0105f1935ad4181	-1
20260501000000	add_organization_billing_flags	2026-12-25 19:42:07.704055+00	t	\\x2de34c4af667d4cd8bc263c27f0526a4a2132022e2eb71ae94fd89edebbfb40cda840055a94e89a21925a317cdff285f	-1
20260502000000	scd2_add_columns	2026-12-25 19:42:07.718952+00	t	\\xe78a73574d86320c0de7fcd43682ee3cdd436dc64d1371f98cb67ef0cdf33097df6e8a92c9a26c5702795144103b085e	-1
20260502000001	scd2_add_discovery_fks_not_valid	2026-12-25 19:42:07.730525+00	t	\\xb49114eb6f8d77cb0c5062619da5c829e5bd65898710efb6207d2804be3677a95eebe88d41d21ae8cba21344fcd63f97	-1
20260502000002	scd2_validate_discovery_fks	2026-12-25 19:42:07.740624+00	t	\\x500201842b9f486d1397c0f0f3ee1a36bc101440d4d97fe0f0bfc971672f1f53f7945aed93c34e2e53d2d9cb913419f1	-1
20260502000003	scd2_backfill_with_metadata	2026-12-25 19:42:07.744647+00	t	\\xd299c1dbf7ec284995dc8a5fcf4b264e4f1ff970085a8631e6d00aa0bc6d6708a5e41d515bb9299c22ef128a958e68e9	-1
20260502000004	scd2_partial_unique_indexes	2026-12-25 19:42:07.770904+00	t	\\xbc30e554c37ec3ca72baa7fc634920257909944dc841231a966845fd4c5bc27ae20606c98867934c872e8883bd56efa1	-1
20260502000005	scd2_drop_old_unique_constraints	2026-12-25 19:42:07.774779+00	t	\\x660c0237299796c6e70a21780d529453a2ac8645f7b122a0b8aa4f362ff780de8849f53a66b71b3ea29ecc66877f47ad	-1
20260502000006	scd2_supporting_indexes	2026-12-25 19:42:07.861626+00	t	\\x4394aaf6951c4b7048f66334fb8c550c55d4cdc06beb29eb7f086a717ee9f26ddeb28e73a7b298633ef517f6c0f84ee0	-1
20260502000007	entitysource_metadata_strip	2026-12-25 19:42:07.864998+00	t	\\x1cfd1a00b100ca0b007be6e8b55f67dde412108f299f94b419a80af45b74b75fdead95637dccb13fdd57fed2f1132446	-1
20260502100000	add_user_email_settings	2026-12-25 19:42:07.866872+00	t	\\xe886b44ca9d3d6461d82b573f617391b8b5f22f18b8113a333aa8c275545ec6455060f68ecbfdd17af86fccc9a500d7a	-1
20260502120000	create_snapshots_table	2026-12-25 19:42:07.871706+00	t	\\x18f829b255b8e11e385903e51182f04fb835aa78ef0090865ce7743f747e4aaaa7b1a7b806a377e9b12af6205aed527a	-1
20260502120001	add_snapshot_id_fks	2026-12-25 19:42:07.882622+00	t	\\x0a080ceaa2922301464b30ea7f25e1f0de5493d15424d07a8dd1f2b4bf1880cf2d25f64d5bf1863f705a1557d867afa2	-1
20260502120002	add_snapshot_id_indexes	2026-12-25 19:42:07.912947+00	t	\\xb7514ff0cf637241d21e90b48214a3a3a5076d0142c99aca39479d2a82cf35e1abdbce8ad5663ca8272d5f74004ae5f9	-1
20260502120003	topology_snapshots_backfill	2026-12-25 19:42:07.91884+00	t	\\x5435da11acf8a9fc37e0520a5b2a959fce84b16080b2a5b67adcf249dea07ae533f858c56f87542152cfc271933c1428	-1
20260502120004	drop_legacy_topology_columns	2026-12-25 19:42:07.929061+00	t	\\xfe45e73be308e6267840664a662cd679fb43469a11f06a168b8b8cfc64b6e86eb10d948271b67a0541481dcc60447769	-1
20260627120000	add_discovery_integration_targets	2026-12-25 19:42:07.931047+00	t	\\x9adf9ea4c36868a3b86067214f8550b8e866aff5d3d6c6ab3d71d1a15ea5e4be0b4349db6d15308fefbceca8403f0cbb	-1
20260703120000	daemon_interfaced_subnets_junction	2026-12-25 19:42:07.936052+00	t	\\xf1399bf8104b1d9cff6a7f66c6040829f01dd64614294295f0ecc27412acc19fd6dd20eff66ce9eadf0cf0c0e8c4353e	-1
20260703120001	drop_discovery_pending_credential_ids	2026-12-25 19:42:07.938202+00	t	\\xc2cfe6f450d000ae36149b042ebcfed938c01487d78ca56a125d72bbeca0de0548824a2396761b3dc647dc80e2e43e80	-1
20260705120000	add_user_session_epoch	2026-12-25 19:42:07.940015+00	t	\\xb296babe8e50ecdd1f50770e12d4234b47ed41cdd826c545debf5f94226672cc2d6fd28eef0483a5fdc8837f5d280d88	-1
20260706120000	drop_credentials_target_ips_and_daemons_capabilities	2026-12-25 19:42:07.942138+00	t	\\xc544c88df68334ac0b3ec180da7ba2030837707f9e3cf2b75b4d56012646c24f8f60f094cc00f05c0f446a2a845e5e98	-1
20260716120000	api_keys_daemon_id	2026-12-25 19:42:07.944934+00	t	\\x484c3b2553bcf81c95aabce4be70b1e2048e097529e04a176a0b75c2edf28ecd0892c959bbd8e8166f621a9dc2dba0dc	-1
20260716120001	api_keys_daemon_id_validate	2026-12-25 19:42:07.947055+00	t	\\x723190451e98f9394b2134dccb89f8eeeb15f6a5644fb88cb24e9e0e7a4ebf5a0c455659930ce2d3096e20c004d7da89	-1
20260716120002	api_keys_daemon_id_unique	2026-12-25 19:42:07.950754+00	t	\\xf788be5a414917ec5c8b9040f85acd352ae3f580dab7e8833db5df19b7d2cf3b43b8a021c03a5082da27eca3bb7a07f0	-1
20260722120000	add_networks_stale_after_hours	2026-12-25 19:42:07.952426+00	t	\\x308d9e04ef943560d3e420c59a3c8017064d59bd28cb63f99c4b562124e2fa038630e71405171901d731420bd9de4e2f	-1
20260727120000	rename_plan_limit_notifications_to_notifications	2026-12-25 19:42:07.955207+00	t	\\x2447c735b8ac6885ae4341738294392f367abcc7c0f5e857bb08523dc5d5a8eccf77db5462b531370a0795135757098d	-1
20260728120000	rename_stale_if_entries_constraints	2026-12-25 19:42:07.959373+00	t	\\x577c54966f8c146a6e5101eb8a2f7f006ef7899ba95ec876be10970b3483b622b254d00dc9c9582efb1862404315764b	-1
20260803120000	drop_organizations_plan_limit_notifications	2026-12-25 19:42:07.961916+00	t	\\xc4c9b44a4cce6cf419cffcbbeade3d5eb119b51f321bdcd3c51a1046d8ec8df81d32f6e76c6472eefdcfae9899ef3107	-1
20260803120001	virtualization_service_id_column	2026-12-25 19:42:07.971188+00	t	\\xe07f6fee751430c94141be6d7ba17390f08f60bdcd01a65072708382b27e9543a9f27fb0cc76bb824940794d6ea67553	-1
20260819120000	hosts_name_source	2026-12-25 19:42:07.97701+00	t	\\x6526859d261bf724e6ac3bb2a51c8588764aab15ecdfad964e06e98bb59f05a753ea2950bdce40cbf7f945d157a230aa	-1
20260824120000	interfaces_neighbor_seen_at	2026-12-25 19:42:07.978967+00	t	\\x70a26934dcc110484dc95100cbc96879504a9bc0ae0fb12ca0effe032816e3282e255d90145c4d2c6bfe2eea351cb4c3	-1
20260826120000	subnets_cidr_source	2026-12-25 19:42:07.982268+00	t	\\x1d8c6a9258f1fd07a08a268cddf5f164bb3b8bb0af34d6d167e480d50b649cbdc5a7b89aa419a218266e9aa1b3d3b497	-1
20260827120000	hosts_firmware_revision	2026-12-25 19:42:07.985681+00	t	\\xa9b3a89986c699c70232d37f5909ab5fecd9c4d2c8708a11b2cad4775494a12080c6664964f942b0079a883f3ecd6ea2	-1
20260827130000	interfaces_unknown_port_facts	2026-12-25 19:42:07.987954+00	t	\\xfa35944166a6c60219a07a6792cd3abbaf909ba78e5494482d73d3d10ddacea618845822dc3dc875542772af742ac38d	-1
20260828120000	hosts_attribute_sources	2026-12-25 19:42:08.01415+00	t	\\x29220b8fb99e5ffb55ca71ea3c05f375214dd77d247d4a54dc7855c5654dbfbbbefceafeb5ddf10710c27085f0a866c4	-1
20260828120001	mac_address_sources	2026-12-25 19:42:08.016769+00	t	\\x39ea28fed133ae2c317bd5fad54e4d16f402ee895b75a6290322e75b434f5502aeddc9f6359d7e95625bb0c0d4ca1d4e	-1
20260828130000	hosts_software_revision	2026-12-25 19:42:08.019668+00	t	\\x83cdafd5691f1bc5fc2345a696ec9fd5c75700693f0011c65d352276d806a6f207f335189153ee8e0fa3fb7e60c18234	-1
20260828140000	ip_addresses_network_mac_index	2026-12-25 19:42:08.023288+00	t	\\x838b853bbb63bcfe0d0976f1c7289960e3133563151c47904ddda0ce5a0078bdc4af9ce07de63d3c024d89b831995535	-1
20260903120000	interfaces_if_descr_optional	2026-12-25 19:42:08.025421+00	t	\\x54495748b0271deebaf7cb06e9e4da9241563e83a162e4bfffaa9e571516223565ab239fcc8bb51fac9e37cbb7625757	-1
20260903120001	interface_neighbor_tables	2026-12-25 19:42:08.050727+00	t	\\xa8352a3ed9b845d96229adcb3e3eb8e796d22a8b6aa794bbc0d2ecafcbf76d68aa59a6e7713f134a57af0acceca3865a	-1
20260908120000	interfaces_ip_configured	2026-12-25 19:42:08.052774+00	t	\\x2467c0b912e78e9cac3818ffdec4157356f6b4a3c96e87a0171d88496439943eacbafefc7a4b51a2b68cc08bbbd29656	-1
20261005120001	rename_networks_to_sites_backfill	2026-12-25 19:42:08.107338+00	t	\\x085c1f2e6ec6b548e7f47fb092519f5f8889629e6198b30bd4a91e4e1d6b5e502513efb213c0601abf444d1f39183f81	-1
20261006120000	host_asset_tag	2026-12-25 19:42:08.109492+00	t	\\x1a9ef01df34f62321f6fdc26f4f75d952000cc366b54217a3107132643258e44957033c5f37b3618ff8d895d01eae918	-1
20261006120100	tag_group_and_icon	2026-12-25 19:42:08.111176+00	t	\\x3bad6e7e42b3a23b29a94462ddefba434ba2e7e92d1d9464db16644d40e45b97d01a83716203f5cda27d7bb5623dd436	-1
20261009120000	user_email_unsubscribe_token	2026-12-25 19:42:08.113455+00	t	\\x41aa0b879e77d264d1d6fc17c65bebe7e2d7796b9785ad79a85b928e23cc93c3cb8a0532ecbc8d72e34fc6e202d25ce1	-1
20261009120001	user_email_unsubscribe_token_index	2026-12-25 19:42:08.116841+00	t	\\x3cdfe6e7f6fe847ff4f18c7ee1d2430ee9833e48c6aa4eb3585c873529bb007b8786c26e6bad1c193ee8cf0dc0b23f0c	-1
20261009120100	tag_groups	2026-12-25 19:42:08.148299+00	t	\\xbdae7fe6cd73793312edbf2c987d3425f1e2c88c9fa98717a9e21550503734aaf67b3a1b804e145269962cd361aaa16a	-1
20261011120000	backfill_interface_credential_milestone	2026-12-25 19:42:08.150371+00	t	\\xfcad57a2a59537e0c9033a6ff906abf7115789554bc06c00c0caa388c220a6a5d3dc880c7aec0df9c6f561b3b94d7477	-1
20261011130000	release_notes	2026-12-25 19:42:08.154228+00	t	\\x46e5e77f7da9f2a01cb042045c01461eeb40b09477a5d2a40f302582b17e2b02e40f6e9dbe40ed1b24e667227ba3a2b3	-1
20261011130001	merge_and_seed_default_credentials	2026-12-25 19:42:08.169473+00	t	\\xc5fc006e4c216dd10154418fd2d52cf3e58b70039498b21a2fc74a1b3e8d9ce34af25da2b6bc197d0c7dff4f9ca910eb	-1
20261012120000	collection_sources	2026-12-25 19:42:08.174023+00	t	\\xfa0a6238fae38ae0c45b9657d540271cf8201a4981d6a16d84c856e8ba192e312b22472db6e2f734e1cd0a56eae723de	-1
20261029120000	unconfirmed_entities	2026-12-25 19:42:08.240496+00	t	\\xb2882cb53e9225fec0318c7ed531021d6aef20dda71386d972c97095771a885b6ff0edea3a785c0b60716fa88af31a28	-1
20261030120000	site_assignments	2026-12-25 19:42:08.259355+00	t	\\xdda847f8830d4d1b6e54d872e8ab95392fe2dcb0628e5ff26d8a6fd90d13c93af9682c8afe8011b1b34d304db68afdae	-1
20261031120000	hypervisor_guest_warnings_and_ssh_logins	2026-12-25 19:42:08.267603+00	t	\\xc2f3e4ab34a0fe5834edc0e0a6df3e67d5e59437be44e35e10b3df45894993ac8c43422b16b059df0561032e41b102eb	-1
20261115120000	discovery_subnets_junction	2026-12-25 19:42:08.287909+00	t	\\xc0be4ae6415fb219174e25beb9e647c3f3dedb0c2d66307462e8956a324b254bf6202c9542445def8f1b477228d58b8d	-1
20261116120000	subnet_vlan_link_source	2026-12-25 19:42:08.290573+00	t	\\x68e5f750f657b2c721413af97e5384f3ff27becb2323fcb1d68bf4d2474a9fa7635d4d78c774f6f8ca66d2adb2c7b3d6	-1
20261117120000	organization_signup_intents	2026-12-25 19:42:08.292415+00	t	\\x0454d086ab55b98beb6154629ecadf09a9f93c4781701ddc90441e2b806ff18a58a00bedebcdc4bed1e32636eaa27240	-1
20261120120000	drop_organizations_onboarding	2026-12-25 19:42:08.294603+00	t	\\x4c4098b66dcd231c532e0130230e5971a801dc50b992c5872979153fe5830bcd5c133cc1b8462e1802ab5947d6f7d344	-1
20261126120000	interface_neighbor_source	2026-12-25 19:42:08.298529+00	t	\\xedfc79bcc17097b3dd4e1d181f0c1531e202fd8507733b1ed00b5e933980fb684fe996eac192fc555d2a04733a00aaa6	-1
20261129120000	split_setup_issue_notifications	2026-12-25 19:42:08.315082+00	t	\\xd192645ba631f6e29abc64b9fe47e94b0dd783d3af72856e41d9073572d473e1da0db686f50d3c50f593be26f4f36d55	-1
20261202120000	drop_vlans_organization_id	2026-12-25 19:42:08.318325+00	t	\\x2f5f8f9ac79b6a6fe37b5f2c2fb9e64f788b6d85e278f948e0775c2a384462ba49a16cd02f2d38c38094f70f02349b0b	-1
20261203120000	license_instance_entitlement_expiry	2026-12-25 19:42:08.319933+00	t	\\x2f391ec20eb717fe98955b25f850757f281c05c37b584c84438983776565e39ac026af99c549a32cc21b6a51e19605b4	-1
20261204120000	server_instance_facts	2026-12-25 19:42:08.322683+00	t	\\xe3c7e6cf309c987b8c19086ae7d3e2444ed18af164a22b838482fed943f07e6913b50a97c7b2a2d35e037e17beb365b4	-1
20261205120000	network_tier_and_spanning_tree	2026-12-25 19:42:08.326097+00	t	\\xd2a532ea133797ce73693684130f04c8e20f4e8ca52bf622e28b355ffee11b08584cdc3749b4ecdaada9f2824c58c2f3	-1
20261207120000	terms_acceptances	2026-12-25 19:42:08.331743+00	t	\\xc031a77073aaaa9240f9fa74efce971d8b7480147f939bbb4e3df54ea6ce07fda398c8529b6e686053918f684f6e3db4	-1
20261207120001	user_last_login_at	2026-12-25 19:42:08.333894+00	t	\\xbbd58c0f1a093c9c9e3e9b91cf79949ab6fbe1fd4880ebdb72a3a02bf89ed02ad494d6955d9af6239ab3902ab37227ed	-1
20261212120000	daemon_install_report	2026-12-25 19:42:08.335446+00	t	\\x7427ef54cddfbabaedd445ce415bf6cc607617854cd1997fc23db4a7a3e36e2f799ee452518746d2894f3ea873e5e97f	-1
20261212130000	servers	2026-12-25 19:42:08.338639+00	t	\\xf70a03b90e9119937cac90d0a1e8199fbaeeea29508573163b38884da86d27d6f10912556e0bc15a02dd7d726816ae9d	-1
20261212130001	servers_one_installing_per_class	2026-12-25 19:42:08.342435+00	t	\\x4b2427a99ea4898cadeb8de7fca96450520951a120a0d53755439f2b35c08682c7b1d89a7a8ddcb891f9e96d0c948312	-1
20261214120000	organization_license_unpaid_from	2026-12-25 19:42:08.344063+00	t	\\x0509f94e9b7fe41631f65b12d409c90191c0accd64cd1a87221c8d15581d33456cdd39c216d62a8b0e1a120234712bb3	-1
20261220120000	client_tag_group	2026-12-25 19:42:08.345658+00	t	\\x4e6c1fe461a86800d2422ca67d9461bf8da70fca4baa431378fb228ae672eb5f7b85cb0aaca4c4c7e6bfdcfa338bf2b6	-1
20261222120000	user_api_key_type	2026-12-25 19:42:08.347844+00	t	\\x32489a7263e2415063f547b3d7fe38ebc61f7f5848983c9f67c1b35573b4b162d04cda3c1943991d70d2faf3aca3c83a	-1
20261224120000	service_detected_definition	2026-12-25 19:42:08.349251+00	t	\\x2ad78ae30862fad6e6a72c0f5373d8a47971c41ccf6114f1c0c9cc3ac102fdb6fc1c6484337a28c6a17b84963b4e02d8	-1
20261224130000	daemon_listen_port	2026-12-25 19:42:08.3511+00	t	\\x3dd0ecfdb910a8f7472944076dec115eaebae06498abc7a6dc15e6cfc7bb95d85a1dedf0831cfd17a83c662340f0d9d7	-1
20260914120000	hosts_hostname_source	2026-12-25 19:42:08.056694+00	t	\\xa57a5dc26c000ec5b0b4aaf66486018f637b1f1228ae994dafa06a653b5afae3d8dd2bb1264f5695c50053d656bccdc2	-1
20260915120000	organization_license_columns	2026-12-25 19:42:08.058926+00	t	\\xd46a3e083f8179128aae52f68541627b57131d66c93d84c2ad0002a7bf6c025f757345490b47d810511d49cd9528525d	-1
20260915120001	organizations_license_entitlement	2026-12-25 19:42:08.060616+00	t	\\x1da434d08d6afb9f0bbe4165f112cae53d3046c8578d4feb88d5f3ea0fa0649cd4bf2a69ac6c2c24978a561a6333fcb9	-1
20260916120000	organization_license_key_issued_at	2026-12-25 19:42:08.062201+00	t	\\x99d66ef126e64532e4e87c1a99b0ac630a2031b1b4c9ba41cbe257b8e3a83e47ec0fe1360a409b5cbb57401326d7a9d3	-1
20260917120000	organization_license_key_type	2026-12-25 19:42:08.063903+00	t	\\xac327476c465df672532ce71bfbe03a0d92ff5cc3053fae9a15fa24100308cda6b08e118267c3c1009118eeb90f46038	-1
20260917130000	organization_bills_by_invoice	2026-12-25 19:42:08.06567+00	t	\\x33bf32d3b3edce4fe6803c326785210f322b9cdfd065440098b53424df7042ba90da1ac6f99ade774f894da1b67b0979	-1
20260930120000	clear_zero_mac_addresses	2026-12-25 19:42:08.069467+00	t	\\xef8416f55b61953f00f1fd249a04c82d63d0d8d510e9db6cae96f79db7a70a61dfc5a22029a6878e74da05e60b63b7dd	-1
20261001120000	add_user_display_settings	2026-12-25 19:42:08.071555+00	t	\\xd7f9afb0762c40085ced713496cf39e9778c4257196e1ba02a0feec1af67eab309df78ce5b753ebde6d250f6fbf3ef32	-1
20261001120001	credential_daemon_os	2026-12-25 19:42:08.074103+00	t	\\xe679b2c2caea51e608200d064b81b02f1f4cee20cfa60a929db29b87666ba8a5d01e5d0739a2b9953f401f4171c11c9d	-1
20261002120000	daemon_os	2026-12-25 19:42:08.07579+00	t	\\x931ef66a80cd751db47512b5f9397a5d7df21aff77cbf28c5a190c69b27ce6040d2e2f2ed3c08e85faf13d28e5cba25f	-1
20261003120000	hosts_os	2026-12-25 19:42:08.078084+00	t	\\xb8a3b3a3e6ec9e21cc64468fa5b691dba7d39556aab7cd28fee01a21fcbde0782952b4b73cbdbd334a17c554769fbdce	-1
20261003130000	organization_license_server_version	2026-12-25 19:42:08.079634+00	t	\\xe2f1bf9692ed8bb1a08a1ae13b53f632fd5f2112d53225bbf13332af26639b9518edb28daa4b3ed98bf71ed4b1002d34	-1
20261004120000	host_virtualization_interface	2026-12-25 19:42:08.08249+00	t	\\x79224f29c669331336f577a5c9f7e5f674dec637f1a879e9c4016e8705af2e921e63cf4ab178cb21af1026317d6e57be	-1
20261004120001	host_virtualization_interface_validate	2026-12-25 19:42:08.084773+00	t	\\xf03d5b6826e7aca5a5efe1ab57878591bfd12ac5c097b1d71e5539348cf9a5e794c2ef19c5fa3ee8aac039920b9f1f4e	-1
20261004120002	host_virtualization_interface_index	2026-12-25 19:42:08.08799+00	t	\\x64e39691a98e9ed761812e1bfdeaa7b8d9aa13eb0401a39fb40dd36f21222ac47dad7f1b4ff9465a3cd0da1af42039ee	-1
20261005120000	rename_networks_to_sites	2026-12-25 19:42:08.10069+00	t	\\x5e08911ddc549e9d522eece781caa57fe42ee4cb6f7d16fb25b63bf6c7f95e897d2cbd12db345040f5a4035d420ace43	-1
20261012130000	discovery_warnings	2026-12-25 19:42:08.191945+00	t	\\xc760d410eaa7d4d14214bf602cd9ba7423c1a328b71768d79bcef0cee51b9b685c37438f74091fb9c3afd6483a98e46c	-1
20261013120000	license_instances	2026-12-25 19:42:08.198313+00	t	\\x86796dc3b14fc5805b84f6c6fd92fa8aaa560a004ea4ca8f4affa76f55b830f8d2403393cddfcf215070e84d499bb5cb	-1
20261013140000	terms_notice_version	2026-12-25 19:42:08.199984+00	t	\\x624bbb290511d7491b8816b152b06194417047e2b9b19eeb8b1d954ec17e6fee77c73d9fd19fb74d62f8c44d66bb1a93	-1
20261019120000	dependency_members_keep_on_delete	2026-12-25 19:42:08.203772+00	t	\\x2391912be8b3a07910ba2240ffe21065efe5836453ee2ba9ee7ca5fda5dea58d701795486c7e03a70909c88e5cb5d595	-1
20261021120000	vlan_and_subnet_sources	2026-12-25 19:42:08.206669+00	t	\\x2535fce0c0903904a1d9bfa86132278e9238231438d3b15be9863c47a362c284cc26d4b4ecb7830ee128a004d3d99878	-1
20261022120000	credential_needs_newer_daemon	2026-12-25 19:42:08.214123+00	t	\\xfcc14b3c03c4c930f7ffa6a0086ff9fe12d35c77ccc331b4469ebaf19ddcff05a1a21801b4f2c36fd7d14df5c403a1a1	-1
20261023120000	snmp_community_credential	2026-12-25 19:42:08.223199+00	t	\\x71e050db43cceee2a66e206cbd87f478cc8a6932440def65d5ea5c79f55ae7339bff4a9e7727b4bd7a9696dc535816cf	-1
20261024120000	topology_device_type_rule	2026-12-25 19:42:08.224861+00	t	\\xb5f60015b76437698dbd4381b285195bc4b866a3d20f1cfb588bd675b92aab51dedce82bcbc29749c5e04ed4e6050d87	-1
20261024120001	google_nest_capitalization	2026-12-25 19:42:08.226851+00	t	\\x204cc0286eea5cba45dded8756cd98207c511b505eef07ce0470fd35104d69092038adc091536ffb2dda65e288d73262	-1
20261025120000	every_org_has_a_plan	2026-12-25 19:42:08.23105+00	t	\\x403a5bebde12227dbbfa913490de00196184c947a72da3d86f39809db010406715561f96eac6839546713c7c9aaf90c4	-1
20261026120000	strip_discovery_run_type_warnings	2026-12-25 19:42:08.234832+00	t	\\xffd0edff777c52348517fd47b5b87eb9406eea878e1168f23c2660786bf1352031ebb04761ed43dc3e6f6886dc5d4f52	-1
20261027120000	hosts_matched_device_type	2026-12-25 19:42:08.237109+00	t	\\xe970e578c2fad70d71c4e1d4a882d5e477e6372d090d93dad467ab8f656738deff5354b05868b59d8c808a2bfb61d8bd	-1
20261108120000	organization_setup_and_entity_source	2026-12-25 19:42:08.275234+00	t	\\xb6a079ad40e031c99f12bb9f5e5911ea84716a1cefcc9429a3f04174acaea84c0851e87665eee8ec171c9f7c64dee5b8	-1
20261114120000	resync_setup_and_entity_source	2026-12-25 19:42:08.279018+00	t	\\x3e11f795ab7866698ab3b9fe978e44c0bba6a794ed325bf842e900f48012caa8b4038772d5e718f142417a651f6b496e	-1
20261127120000	container_orchestration	2026-12-25 19:42:08.301918+00	t	\\xf110e2a1a33206eee9f140df7eeedc6562c63cf1be75d99677fdaf0b45a09e6161133064b348aac374c74b78afd35805	-1
20261128120000	remove_discovered_whole_address_space_subnets	2026-12-25 19:42:08.307016+00	t	\\x7d5918e0f478489f37464e0f36359d010557a0a996969a5e0668c252c7e74bc7889f8a68ce8fb887601e7c48f58ccbbc	-1
\.


--
-- Data for Name: api_keys; Type: TABLE DATA; Schema: public; Owner: postgres
--

COPY public.api_keys (id, key, site_id, name, created_at, updated_at, last_used, expires_at, is_enabled, plaintext, daemon_id) FROM stdin;
a6a8e86c-8dd6-45d5-84de-bd5233a7d6b1	b85224a42d2e500e76b080ee8297424620f453c5ed1b03842428314dfdee1bd9	b96af724-0f9c-4409-986d-90b1c2c124ff	Compat Test API Key	2026-12-25 19:52:39.121008+00	2026-12-25 19:52:59.540642+00	2026-12-25 19:52:59.540638+00	\N	t	\N	\N
6b0f7985-ff82-44a0-a792-037e25883d20	aba488c69a515d82ff8ebda4978772470640ea33be97f7698de139552bd5a791	b96af724-0f9c-4409-986d-90b1c2c124ff	Scanopy Integrated Daemon API Key	2026-12-25 19:43:07.80866+00	2026-12-25 19:53:22.071543+00	2026-12-25 19:53:22.071538+00	\N	t	\N	d9503856-47aa-437a-a435-781c5c8682f1
32513e1f-e34f-478b-8d59-7b87b45d9fcb	bf7e3c06742e3d02610f51d61ac0abd3f0770062a84f8fc62526e1b13285e6dc	b96af724-0f9c-4409-986d-90b1c2c124ff	scanopy-daemon-serverpoll API Key	2026-12-25 19:45:04.703428+00	2026-12-25 19:53:24.449818+00	2026-12-25 19:53:24.449814+00	\N	t	scp_d_0znlvAhdlCI9pMGbZRRlhZNjtixKsob9	dfe90406-2a79-4ee9-a367-8175b6764e76
\.


--
-- Data for Name: bindings; Type: TABLE DATA; Schema: public; Owner: postgres
--

COPY public.bindings (id, site_id, service_id, binding_type, ip_address_id, port_id, created_at, updated_at, valid_from, valid_to, lineage_id, last_seen_at, last_discovery_id, first_discovery_id, snapshot_id) FROM stdin;
676df18c-e5eb-4ee1-8646-c55e9faa1cad	b96af724-0f9c-4409-986d-90b1c2c124ff	8a897619-83a3-4426-8407-140c07eaa6de	Port	2cb3fe46-06dd-4d71-b186-e7e3cdf3fe1b	62c2afd7-7659-43a8-9606-9afc72cefc4c	2026-02-02 14:20:51.242351+00	2026-02-02 14:20:51.242351+00	2026-12-25 19:53:08.756581+00	\N	\N	2026-12-25 19:53:08.756584+00	\N	\N	\N
\.


--
-- Data for Name: credentials; Type: TABLE DATA; Schema: public; Owner: postgres
--

COPY public.credentials (id, organization_id, name, credential_type, created_at, updated_at, daemon_os, description, login_credential_id, source) FROM stdin;
9f776210-2afc-4a43-8108-d543507e6f1f	9a74197b-11dc-4942-8c90-f02506cd622d	SNMP (public)	{"type": "SnmpCommunity", "community": {"mode": "Inline", "value": "public"}}	2026-12-25 19:43:07.655667+00	2026-12-25 19:43:07.655667+00	\N	Assigned to every new site. Tries the SNMP community "public" on every host, over v2c and then v1.	\N	{"type": "System"}
05828e1b-3a91-4df3-8ae5-0a6259066ceb	9a74197b-11dc-4942-8c90-f02506cd622d	Docker socket	{"type": "DockerSocket"}	2026-12-25 19:43:07.661642+00	2026-12-25 19:43:07.661642+00	\N	Added to every new daemon. Reads the local Docker socket at its default path.	\N	{"type": "System"}
fed73814-47d5-42d7-bbd4-3109435d0dee	9a74197b-11dc-4942-8c90-f02506cd622d	Podman socket	{"type": "PodmanSocket"}	2026-12-25 19:43:07.666964+00	2026-12-25 19:43:07.666964+00	\N	Added to every new daemon. Reads the local Podman socket at its default path.	\N	{"type": "System"}
\.


--
-- Data for Name: daemon_interfaced_subnets; Type: TABLE DATA; Schema: public; Owner: postgres
--

COPY public.daemon_interfaced_subnets (daemon_id, subnet_id) FROM stdin;
\.


--
-- Data for Name: daemons; Type: TABLE DATA; Schema: public; Owner: postgres
--

COPY public.daemons (id, site_id, host_id, created_at, last_seen, updated_at, mode, url, name, version, user_id, api_key_id, is_unreachable, standby, standby_cleared_at, os, install_report, listen_port) FROM stdin;
d9503856-47aa-437a-a435-781c5c8682f1	b96af724-0f9c-4409-986d-90b1c2c124ff	e09082df-a63a-4359-a032-c59ced59d9f0	2026-12-25 19:43:07.82921+00	2026-12-25 19:53:22.074554+00	2026-12-25 19:53:22.075904+00	"daemon_poll"		Scanopy Integrated Daemon	0.20.8	68c02b8e-13fb-4dae-b018-283a16267cce	6b0f7985-ff82-44a0-a792-037e25883d20	f	f	\N	"linux"	\N	\N
dfe90406-2a79-4ee9-a367-8175b6764e76	b96af724-0f9c-4409-986d-90b1c2c124ff	548d51ee-2697-4f77-941e-d7f1f00dbc57	2026-12-25 19:45:04.713728+00	2026-12-25 19:53:24.453298+00	2026-12-25 19:53:24.454281+00	"server_poll"	https://daemon-serverpoll:60074	scanopy-daemon-serverpoll	0.20.8	68c02b8e-13fb-4dae-b018-283a16267cce	32513e1f-e34f-478b-8d59-7b87b45d9fcb	f	f	2026-12-25 19:53:24.453298+00	"linux"	\N	\N
\.


--
-- Data for Name: dependencies; Type: TABLE DATA; Schema: public; Owner: postgres
--

COPY public.dependencies (id, site_id, name, description, created_at, updated_at, source, color, edge_style, dependency_type, member_type, valid_from, valid_to, lineage_id, snapshot_id) FROM stdin;
bd39305f-e3ca-4c62-8a82-d35c5bcc017d	b96af724-0f9c-4409-986d-90b1c2c124ff		\N	2026-12-25 19:52:38.508978+00	2026-12-25 19:52:38.508978+00	{"type": "Manual"}	Yellow	"Bezier"	RequestPath	Services	2026-12-25 19:52:38.508978+00	\N	\N	\N
\.


--
-- Data for Name: dependency_members; Type: TABLE DATA; Schema: public; Owner: postgres
--

COPY public.dependency_members (id, dependency_id, binding_id, "position", created_at, service_id, valid_from, valid_to, lineage_id, snapshot_id) FROM stdin;
\.


--
-- Data for Name: discovery; Type: TABLE DATA; Schema: public; Owner: postgres
--

COPY public.discovery (id, site_id, daemon_id, run_type, discovery_type, name, created_at, updated_at, scan_count, force_full_scan, integration_targets) FROM stdin;
3f6d2d0d-e4cd-41dd-9d7d-fee72c6fcd40	b96af724-0f9c-4409-986d-90b1c2c124ff	d9503856-47aa-437a-a435-781c5c8682f1	{"type": "Historical", "results": {"error": "The daemon was idle while the server had it running this scan, and never reported how the scan ended", "phase": "Failed", "reason": "DaemonDroppedSession", "site_id": "b96af724-0f9c-4409-986d-90b1c2c124ff", "progress": 0, "warnings": [], "daemon_id": "d9503856-47aa-437a-a435-781c5c8682f1", "session_id": "7f54ecab-3771-4583-a7d0-f12569030e17", "started_at": "2026-03-08T07:07:07.259553889Z", "finished_at": "2026-12-25T19:52:40.807678Z", "discovery_id": null, "daemon_version": "0.20.0", "discovery_type": {"type": "SelfReport", "host_id": "f738b076-a24e-4db2-800c-a0f10bb44b16"}, "last_update_at": "2026-12-25T19:52:39.838190Z", "hosts_discovered": null, "estimated_remaining_secs": null}}	{"type": "SelfReport", "host_id": "f738b076-a24e-4db2-800c-a0f10bb44b16"}	Self Report — My Site	2026-03-08 07:07:07.259553+00	2026-12-25 19:52:40.809241+00	0	f	[]
e6836fea-8044-444e-ab29-a09be95e091f	b96af724-0f9c-4409-986d-90b1c2c124ff	d9503856-47aa-437a-a435-781c5c8682f1	{"type": "Scheduled", "enabled": true, "last_run": "2026-12-25T19:43:36.257039Z", "timezone": null, "cron_schedule": "0 0 0 * * 0"}	{"type": "Unified", "host_id": "e09082df-a63a-4359-a032-c59ced59d9f0", "subnet_ids": null, "scan_settings": {"arp_retries": null, "arp_rate_pps": null, "is_full_scan": false, "scan_rate_pps": null, "use_npcap_arp": false, "arp_scan_cutoff": null, "full_scan_interval": null, "port_scan_batch_size": null, "max_discovery_duration": null, "probe_raw_socket_ports": false, "trust_port_only_detections": false}, "host_naming_fallback": "BestService"}	Discovery	2026-12-25 19:43:07.834085+00	2026-12-25 19:45:04.401368+00	1	f	[]
7ec4be15-b6f2-4dbe-bf26-22460cff1be1	b96af724-0f9c-4409-986d-90b1c2c124ff	d9503856-47aa-437a-a435-781c5c8682f1	{"type": "Historical", "results": {"error": null, "phase": "Complete", "reason": "Completed", "site_id": "b96af724-0f9c-4409-986d-90b1c2c124ff", "progress": 100, "warnings": [], "daemon_id": "d9503856-47aa-437a-a435-781c5c8682f1", "session_id": "3cb1a541-0180-4104-8cec-4400d3816b04", "started_at": "2026-12-25T19:44:06.286213Z", "finished_at": "2026-12-25T19:45:04.368798Z", "discovery_id": "e6836fea-8044-444e-ab29-a09be95e091f", "daemon_version": "0.20.8", "discovery_type": {"type": "Unified", "host_id": "e09082df-a63a-4359-a032-c59ced59d9f0", "subnet_ids": ["6f75282e-fd9d-4690-b4e2-80950439f0ea", "41e01d7c-806f-4959-888d-d51059822157"], "scan_settings": {"arp_retries": null, "arp_rate_pps": null, "is_full_scan": false, "scan_rate_pps": null, "use_npcap_arp": false, "arp_scan_cutoff": null, "full_scan_interval": null, "port_scan_batch_size": null, "max_discovery_duration": null, "probe_raw_socket_ports": false, "trust_port_only_detections": false}, "host_naming_fallback": "BestService"}, "last_update_at": "2026-12-25T19:45:04.393893Z", "hosts_discovered": 6, "last_activity_at": "2026-12-25T19:45:04.361Z", "estimated_remaining_secs": 30}}	{"type": "Unified", "host_id": "e09082df-a63a-4359-a032-c59ced59d9f0", "subnet_ids": ["6f75282e-fd9d-4690-b4e2-80950439f0ea", "41e01d7c-806f-4959-888d-d51059822157"], "scan_settings": {"arp_retries": null, "arp_rate_pps": null, "is_full_scan": false, "scan_rate_pps": null, "use_npcap_arp": false, "arp_scan_cutoff": null, "full_scan_interval": null, "port_scan_batch_size": null, "max_discovery_duration": null, "probe_raw_socket_ports": false, "trust_port_only_detections": false}, "host_naming_fallback": "BestService"}	Discovery	2026-12-25 19:44:06.286213+00	2026-12-25 19:45:04.400242+00	0	f	[]
3fce4358-950b-4446-b763-c044fd6ba2bf	b96af724-0f9c-4409-986d-90b1c2c124ff	d9503856-47aa-437a-a435-781c5c8682f1	{"type": "Historical", "results": {"error": "The daemon was idle while the server had it running this scan, and never reported how the scan ended", "phase": "Failed", "reason": "DaemonDroppedSession", "site_id": "b96af724-0f9c-4409-986d-90b1c2c124ff", "progress": 0, "warnings": [], "daemon_id": "d9503856-47aa-437a-a435-781c5c8682f1", "session_id": "c10d2eae-1267-4023-997e-5a51fdf97281", "started_at": "2026-02-10T04:17:03.486983028Z", "finished_at": "2026-12-25T19:52:40.810228Z", "discovery_id": null, "daemon_version": "0.20.0", "discovery_type": {"type": "Network", "subnet_ids": null, "snmp_credentials": {"daemon_os": null, "ip_overrides": [], "default_credential": null, "default_credential_id": null}, "host_naming_fallback": "BestService"}, "last_update_at": "2026-12-25T19:52:39.449329Z", "hosts_discovered": null, "estimated_remaining_secs": null}}	{"type": "Network", "subnet_ids": null, "snmp_credentials": {"daemon_os": null, "ip_overrides": [], "default_credential": null, "default_credential_id": null}, "host_naming_fallback": "BestService"}	Network Discovery — My Site	2026-02-10 04:17:03.486983+00	2026-12-25 19:52:40.811953+00	0	f	[]
4c1f9ef9-8e40-4a69-af2e-fbf22cf3503b	b96af724-0f9c-4409-986d-90b1c2c124ff	d9503856-47aa-437a-a435-781c5c8682f1	{"type": "Historical", "results": {"error": "The daemon was idle while the server had it running this scan, and never reported how the scan ended", "phase": "Failed", "reason": "DaemonDroppedSession", "site_id": "b96af724-0f9c-4409-986d-90b1c2c124ff", "progress": 0, "warnings": [], "daemon_id": "d9503856-47aa-437a-a435-781c5c8682f1", "session_id": "1a182cd9-9710-482e-8645-d95c40db018a", "started_at": "2026-01-26T14:03:24.338877430Z", "finished_at": "2026-12-25T19:52:40.823625Z", "discovery_id": null, "daemon_version": "0.20.0", "discovery_type": {"type": "SelfReport", "host_id": "7891ed81-377c-4eca-b05e-bc8a17129f90"}, "last_update_at": "2026-12-25T19:52:40.168224Z", "hosts_discovered": null, "estimated_remaining_secs": null}}	{"type": "SelfReport", "host_id": "7891ed81-377c-4eca-b05e-bc8a17129f90"}	Self Report — My Site	2026-01-26 14:03:24.338877+00	2026-12-25 19:52:40.825332+00	0	f	[]
86510097-f458-4ac1-b351-040752c7409e	b96af724-0f9c-4409-986d-90b1c2c124ff	dfe90406-2a79-4ee9-a367-8175b6764e76	{"type": "Scheduled", "enabled": true, "last_run": "2026-12-25T19:45:38.551815Z", "timezone": null, "cron_schedule": "0 0 0 * * 0"}	{"type": "Unified", "host_id": "548d51ee-2697-4f77-941e-d7f1f00dbc57", "subnet_ids": null, "scan_settings": {"arp_retries": null, "arp_rate_pps": null, "is_full_scan": false, "scan_rate_pps": null, "use_npcap_arp": false, "arp_scan_cutoff": null, "full_scan_interval": null, "port_scan_batch_size": null, "max_discovery_duration": null, "probe_raw_socket_ports": false, "trust_port_only_detections": false}, "host_naming_fallback": "BestService"}	Discovery	2026-12-25 19:45:04.716869+00	2026-12-25 19:49:38.425805+00	1	f	[]
94f350e1-9c74-4ad6-8382-346c123a006f	b96af724-0f9c-4409-986d-90b1c2c124ff	dfe90406-2a79-4ee9-a367-8175b6764e76	{"type": "AdHoc", "last_run": "2026-12-25T19:45:39.015914Z"}	{"type": "Unified", "host_id": "548d51ee-2697-4f77-941e-d7f1f00dbc57", "subnet_ids": null, "scan_settings": {"arp_retries": null, "arp_rate_pps": null, "is_full_scan": false, "scan_rate_pps": null, "use_npcap_arp": false, "arp_scan_cutoff": null, "full_scan_interval": null, "port_scan_batch_size": null, "max_discovery_duration": null, "probe_raw_socket_ports": false, "trust_port_only_detections": false}, "host_naming_fallback": "BestService"}	ServerPoll Integration Test Discovery	2026-12-25 19:45:39.004161+00	2026-12-25 19:52:38.471592+00	1	f	[]
65ae7ec5-7c69-4389-b581-14e745fdf284	b96af724-0f9c-4409-986d-90b1c2c124ff	d9503856-47aa-437a-a435-781c5c8682f1	{"type": "Historical", "results": {"error": "The daemon was idle while the server had it running this scan, and never reported how the scan ended", "phase": "Failed", "reason": "DaemonDroppedSession", "site_id": "b96af724-0f9c-4409-986d-90b1c2c124ff", "progress": 0, "warnings": [], "daemon_id": "d9503856-47aa-437a-a435-781c5c8682f1", "session_id": "6845dcc8-6ea0-47af-9ce3-054b8cf1f667", "started_at": "2026-03-05T07:51:16.290920787Z", "finished_at": "2026-12-25T19:52:40.842282Z", "discovery_id": null, "daemon_version": "0.20.0", "discovery_type": {"type": "SelfReport", "host_id": "1438e666-92b6-4fad-bc37-aa2717d9ba42"}, "last_update_at": "2026-12-25T19:52:40.177311Z", "hosts_discovered": null, "estimated_remaining_secs": null}}	{"type": "SelfReport", "host_id": "1438e666-92b6-4fad-bc37-aa2717d9ba42"}	Self Report — My Site	2026-03-05 07:51:16.29092+00	2026-12-25 19:52:40.843903+00	0	f	[]
91da92b4-30fb-499f-8a70-60686ded95bc	b96af724-0f9c-4409-986d-90b1c2c124ff	dfe90406-2a79-4ee9-a367-8175b6764e76	{"type": "Historical", "results": {"error": null, "phase": "Complete", "reason": "Completed", "site_id": "b96af724-0f9c-4409-986d-90b1c2c124ff", "progress": 100, "warnings": [], "daemon_id": "dfe90406-2a79-4ee9-a367-8175b6764e76", "session_id": "79c5fb48-5d87-4155-8018-987b54ff0ab8", "started_at": "2026-12-25T19:46:38.434654Z", "finished_at": "2026-12-25T19:49:09.562775Z", "discovery_id": "86510097-f458-4ac1-b351-040752c7409e", "daemon_version": "0.20.8", "discovery_type": {"type": "Unified", "host_id": "548d51ee-2697-4f77-941e-d7f1f00dbc57", "subnet_ids": ["ae0ccc90-4941-43d0-ac15-223b9834e4ed", "8ab1463e-bce6-4497-ae7e-d9bb2df6be50"], "scan_settings": {"arp_retries": null, "arp_rate_pps": null, "is_full_scan": false, "scan_rate_pps": null, "use_npcap_arp": false, "arp_scan_cutoff": null, "full_scan_interval": null, "port_scan_batch_size": null, "max_discovery_duration": null, "probe_raw_socket_ports": false, "trust_port_only_detections": false}, "host_naming_fallback": "BestService"}, "last_update_at": "2026-12-25T19:49:38.421128Z", "hosts_discovered": null, "last_activity_at": "2026-12-25T19:49:03.562Z", "estimated_remaining_secs": null}}	{"type": "Unified", "host_id": "548d51ee-2697-4f77-941e-d7f1f00dbc57", "subnet_ids": ["ae0ccc90-4941-43d0-ac15-223b9834e4ed", "8ab1463e-bce6-4497-ae7e-d9bb2df6be50"], "scan_settings": {"arp_retries": null, "arp_rate_pps": null, "is_full_scan": false, "scan_rate_pps": null, "use_npcap_arp": false, "arp_scan_cutoff": null, "full_scan_interval": null, "port_scan_batch_size": null, "max_discovery_duration": null, "probe_raw_socket_ports": false, "trust_port_only_detections": false}, "host_naming_fallback": "BestService"}	Discovery	2026-12-25 19:46:38.434654+00	2026-12-25 19:49:38.424726+00	0	f	[]
bf9a68e5-37cc-4e4a-a54b-9cae8ad1f10e	b96af724-0f9c-4409-986d-90b1c2c124ff	dfe90406-2a79-4ee9-a367-8175b6764e76	{"type": "Historical", "results": {"error": null, "phase": "Complete", "reason": "Completed", "site_id": "b96af724-0f9c-4409-986d-90b1c2c124ff", "progress": 100, "warnings": [], "daemon_id": "dfe90406-2a79-4ee9-a367-8175b6764e76", "session_id": "206b7250-8995-402a-8b12-9b8aeddf6396", "started_at": "2026-12-25T19:49:38.487191Z", "finished_at": "2026-12-25T19:52:09.060803Z", "discovery_id": "94f350e1-9c74-4ad6-8382-346c123a006f", "daemon_version": "0.20.8", "discovery_type": {"type": "Unified", "host_id": "548d51ee-2697-4f77-941e-d7f1f00dbc57", "subnet_ids": ["8ab1463e-bce6-4497-ae7e-d9bb2df6be50", "ae0ccc90-4941-43d0-ac15-223b9834e4ed"], "scan_settings": {"arp_retries": null, "arp_rate_pps": null, "is_full_scan": false, "scan_rate_pps": null, "use_npcap_arp": false, "arp_scan_cutoff": null, "full_scan_interval": null, "port_scan_batch_size": null, "max_discovery_duration": null, "probe_raw_socket_ports": false, "trust_port_only_detections": false}, "host_naming_fallback": "BestService"}, "last_update_at": "2026-12-25T19:52:38.467066Z", "hosts_discovered": null, "last_activity_at": "2026-12-25T19:52:03.059Z", "estimated_remaining_secs": null}}	{"type": "Unified", "host_id": "548d51ee-2697-4f77-941e-d7f1f00dbc57", "subnet_ids": ["8ab1463e-bce6-4497-ae7e-d9bb2df6be50", "ae0ccc90-4941-43d0-ac15-223b9834e4ed"], "scan_settings": {"arp_retries": null, "arp_rate_pps": null, "is_full_scan": false, "scan_rate_pps": null, "use_npcap_arp": false, "arp_scan_cutoff": null, "full_scan_interval": null, "port_scan_batch_size": null, "max_discovery_duration": null, "probe_raw_socket_ports": false, "trust_port_only_detections": false}, "host_naming_fallback": "BestService"}	ServerPoll Integration Test Discovery	2026-12-25 19:49:38.487191+00	2026-12-25 19:52:38.470642+00	0	f	[]
fd192f46-198e-438d-ad63-4780fcc55855	b96af724-0f9c-4409-986d-90b1c2c124ff	d9503856-47aa-437a-a435-781c5c8682f1	{"type": "Historical", "results": {"error": "The daemon was idle while the server had it running this scan, and never reported how the scan ended", "phase": "Failed", "reason": "DaemonDroppedSession", "site_id": "b96af724-0f9c-4409-986d-90b1c2c124ff", "progress": 0, "warnings": [], "daemon_id": "d9503856-47aa-437a-a435-781c5c8682f1", "session_id": "c1eaa2e7-7631-418b-8d5f-74597c08a4f5", "started_at": "2026-10-31T00:21:22.175714347Z", "finished_at": "2026-12-25T19:52:40.800084Z", "discovery_id": null, "daemon_version": "0.20.0", "discovery_type": {"type": "Unified", "host_id": "a20cea9a-e475-4818-80d1-32a346c0085e", "subnet_ids": null, "scan_settings": {"arp_retries": null, "arp_rate_pps": null, "is_full_scan": false, "scan_rate_pps": null, "use_npcap_arp": false, "arp_scan_cutoff": null, "full_scan_interval": null, "port_scan_batch_size": null, "max_discovery_duration": null, "probe_raw_socket_ports": false, "trust_port_only_detections": false}, "host_naming_fallback": "BestService"}, "last_update_at": "2026-12-25T19:52:40.473305Z", "hosts_discovered": null, "estimated_remaining_secs": null}}	{"type": "Unified", "host_id": "a20cea9a-e475-4818-80d1-32a346c0085e", "subnet_ids": null, "scan_settings": {"arp_retries": null, "arp_rate_pps": null, "is_full_scan": false, "scan_rate_pps": null, "use_npcap_arp": false, "arp_scan_cutoff": null, "full_scan_interval": null, "port_scan_batch_size": null, "max_discovery_duration": null, "probe_raw_socket_ports": false, "trust_port_only_detections": false}, "host_naming_fallback": "BestService"}	Discovery	2026-10-31 00:21:22.175714+00	2026-12-25 19:52:40.801215+00	0	f	[]
d54d8f11-8ec0-40db-ae44-1bf16bf258dd	b96af724-0f9c-4409-986d-90b1c2c124ff	d9503856-47aa-437a-a435-781c5c8682f1	{"type": "Historical", "results": {"error": "The daemon was idle while the server had it running this scan, and never reported how the scan ended", "phase": "Failed", "reason": "DaemonDroppedSession", "site_id": "b96af724-0f9c-4409-986d-90b1c2c124ff", "progress": 0, "warnings": [], "daemon_id": "d9503856-47aa-437a-a435-781c5c8682f1", "session_id": "abba33fb-bf1f-4e8b-985f-6a2d0b5d0380", "started_at": "2026-03-05T07:45:05.101080671Z", "finished_at": "2026-12-25T19:52:40.803843Z", "discovery_id": null, "daemon_version": "0.20.0", "discovery_type": {"type": "Network", "subnet_ids": null, "snmp_credentials": {"daemon_os": null, "ip_overrides": [], "default_credential": null, "default_credential_id": null}, "host_naming_fallback": "BestService"}, "last_update_at": "2026-12-25T19:52:40.163768Z", "hosts_discovered": null, "estimated_remaining_secs": null}}	{"type": "Network", "subnet_ids": null, "snmp_credentials": {"daemon_os": null, "ip_overrides": [], "default_credential": null, "default_credential_id": null}, "host_naming_fallback": "BestService"}	Network Discovery — My Site	2026-03-05 07:45:05.10108+00	2026-12-25 19:52:40.805503+00	0	f	[]
03768fbe-6f1f-4848-b7ca-604b89b25f2a	b96af724-0f9c-4409-986d-90b1c2c124ff	d9503856-47aa-437a-a435-781c5c8682f1	{"type": "Historical", "results": {"error": "The daemon was idle while the server had it running this scan, and never reported how the scan ended", "phase": "Failed", "reason": "DaemonDroppedSession", "site_id": "b96af724-0f9c-4409-986d-90b1c2c124ff", "progress": 0, "warnings": [], "daemon_id": "d9503856-47aa-437a-a435-781c5c8682f1", "session_id": "110d0739-6875-498e-9ed5-5c7c0dec84ca", "started_at": "2026-03-05T07:38:20.117782332Z", "finished_at": "2026-12-25T19:52:40.813787Z", "discovery_id": null, "daemon_version": "0.20.0", "discovery_type": {"type": "SelfReport", "host_id": "9b3486eb-3e41-4b56-8062-c98ad29f0a3a"}, "last_update_at": "2026-12-25T19:52:40.111569Z", "hosts_discovered": null, "estimated_remaining_secs": null}}	{"type": "SelfReport", "host_id": "9b3486eb-3e41-4b56-8062-c98ad29f0a3a"}	Self Report — My Site	2026-03-05 07:38:20.117782+00	2026-12-25 19:52:40.815591+00	0	f	[]
159cb5c9-ce21-447f-a47f-99387aa0b935	b96af724-0f9c-4409-986d-90b1c2c124ff	d9503856-47aa-437a-a435-781c5c8682f1	{"type": "Historical", "results": {"error": "The daemon was idle while the server had it running this scan, and never reported how the scan ended", "phase": "Failed", "reason": "DaemonDroppedSession", "site_id": "b96af724-0f9c-4409-986d-90b1c2c124ff", "progress": 0, "warnings": [], "daemon_id": "d9503856-47aa-437a-a435-781c5c8682f1", "session_id": "14a48b0e-4297-410e-b019-b1d98130f2c0", "started_at": "2026-02-10T04:10:50.083304178Z", "finished_at": "2026-12-25T19:52:40.816619Z", "discovery_id": null, "daemon_version": "0.20.0", "discovery_type": {"type": "Network", "subnet_ids": null, "snmp_credentials": {"daemon_os": null, "ip_overrides": [], "default_credential": null, "default_credential_id": null}, "host_naming_fallback": "BestService"}, "last_update_at": "2026-12-25T19:52:39.444819Z", "hosts_discovered": null, "estimated_remaining_secs": null}}	{"type": "Network", "subnet_ids": null, "snmp_credentials": {"daemon_os": null, "ip_overrides": [], "default_credential": null, "default_credential_id": null}, "host_naming_fallback": "BestService"}	Network Discovery — My Site	2026-02-10 04:10:50.083304+00	2026-12-25 19:52:40.818357+00	0	f	[]
8597ef07-f6af-4df7-ab7f-ce54198e6535	b96af724-0f9c-4409-986d-90b1c2c124ff	d9503856-47aa-437a-a435-781c5c8682f1	{"type": "Historical", "results": {"error": "The daemon was idle while the server had it running this scan, and never reported how the scan ended", "phase": "Failed", "reason": "DaemonDroppedSession", "site_id": "b96af724-0f9c-4409-986d-90b1c2c124ff", "progress": 0, "warnings": [], "daemon_id": "d9503856-47aa-437a-a435-781c5c8682f1", "session_id": "61efb9ca-2ac2-4ab8-858e-07da2d3ef161", "started_at": "2026-02-10T04:10:20.090437467Z", "finished_at": "2026-12-25T19:52:40.820640Z", "discovery_id": null, "daemon_version": "0.20.0", "discovery_type": {"type": "SelfReport", "host_id": "45cb5c93-df81-41f1-9047-97867efb47bb"}, "last_update_at": "2026-12-25T19:52:39.396296Z", "hosts_discovered": null, "estimated_remaining_secs": null}}	{"type": "SelfReport", "host_id": "45cb5c93-df81-41f1-9047-97867efb47bb"}	Self Report — My Site	2026-02-10 04:10:20.090437+00	2026-12-25 19:52:40.822292+00	0	f	[]
2c613770-c528-424a-86ac-af9cbcb38f8d	b96af724-0f9c-4409-986d-90b1c2c124ff	d9503856-47aa-437a-a435-781c5c8682f1	{"type": "Historical", "results": {"error": "The daemon was idle while the server had it running this scan, and never reported how the scan ended", "phase": "Failed", "reason": "DaemonDroppedSession", "site_id": "b96af724-0f9c-4409-986d-90b1c2c124ff", "progress": 0, "warnings": [], "daemon_id": "d9503856-47aa-437a-a435-781c5c8682f1", "session_id": "947c4ec5-0754-4116-8282-283b6a09f803", "started_at": "2026-03-05T07:38:50.115878953Z", "finished_at": "2026-12-25T19:52:40.826381Z", "discovery_id": null, "daemon_version": "0.20.0", "discovery_type": {"type": "Network", "subnet_ids": null, "snmp_credentials": {"daemon_os": null, "ip_overrides": [], "default_credential": null, "default_credential_id": null}, "host_naming_fallback": "BestService"}, "last_update_at": "2026-12-25T19:52:40.158917Z", "hosts_discovered": null, "estimated_remaining_secs": null}}	{"type": "Network", "subnet_ids": null, "snmp_credentials": {"daemon_os": null, "ip_overrides": [], "default_credential": null, "default_credential_id": null}, "host_naming_fallback": "BestService"}	Network Discovery — My Site	2026-03-05 07:38:50.115878+00	2026-12-25 19:52:40.828011+00	0	f	[]
a42cd2a6-711a-4286-8ded-f592aa51cedb	b96af724-0f9c-4409-986d-90b1c2c124ff	d9503856-47aa-437a-a435-781c5c8682f1	{"type": "Historical", "results": {"error": "The daemon was idle while the server had it running this scan, and never reported how the scan ended", "phase": "Failed", "reason": "DaemonDroppedSession", "site_id": "b96af724-0f9c-4409-986d-90b1c2c124ff", "progress": 0, "warnings": [], "daemon_id": "d9503856-47aa-437a-a435-781c5c8682f1", "session_id": "b5591b69-0dfe-41fa-87c1-3d5e140cca15", "started_at": "2026-03-06T07:04:38.164982988Z", "finished_at": "2026-12-25T19:52:42.715213Z", "discovery_id": null, "daemon_version": "0.20.7", "discovery_type": {"type": "Network", "subnet_ids": null, "snmp_credentials": {"daemon_os": null, "ip_overrides": [], "default_credential": null, "default_credential_id": null}, "host_naming_fallback": "BestService"}, "last_update_at": "2026-12-25T19:52:41.925559Z", "hosts_discovered": null, "estimated_remaining_secs": null}}	{"type": "Network", "subnet_ids": null, "snmp_credentials": {"daemon_os": null, "ip_overrides": [], "default_credential": null, "default_credential_id": null}, "host_naming_fallback": "BestService"}	Network Discovery — My Site	2026-03-06 07:04:38.164982+00	2026-12-25 19:52:42.716652+00	0	f	[]
e1cfd8c2-c032-47d5-a83c-92188ecd16f4	b96af724-0f9c-4409-986d-90b1c2c124ff	d9503856-47aa-437a-a435-781c5c8682f1	{"type": "Historical", "results": {"error": "The daemon was idle while the server had it running this scan, and never reported how the scan ended", "phase": "Failed", "reason": "DaemonDroppedSession", "site_id": "b96af724-0f9c-4409-986d-90b1c2c124ff", "progress": 0, "warnings": [], "daemon_id": "d9503856-47aa-437a-a435-781c5c8682f1", "session_id": "10fdd8f4-03b6-44ea-adb6-27e74136b365", "started_at": "2026-04-18T01:11:10.955161679Z", "finished_at": "2026-12-25T19:52:42.721100Z", "discovery_id": null, "daemon_version": "0.20.7", "discovery_type": {"type": "Network", "subnet_ids": null, "snmp_credentials": {"daemon_os": null, "ip_overrides": [], "default_credential": null, "default_credential_id": null}, "host_naming_fallback": "BestService"}, "last_update_at": "2026-12-25T19:52:42.302036Z", "hosts_discovered": null, "estimated_remaining_secs": null}}	{"type": "Network", "subnet_ids": null, "snmp_credentials": {"daemon_os": null, "ip_overrides": [], "default_credential": null, "default_credential_id": null}, "host_naming_fallback": "BestService"}	Network Discovery — My Site	2026-04-18 01:11:10.955161+00	2026-12-25 19:52:42.722633+00	0	f	[]
56c9ac3c-0ffb-40a2-acf4-248668425dce	b96af724-0f9c-4409-986d-90b1c2c124ff	d9503856-47aa-437a-a435-781c5c8682f1	{"type": "Historical", "results": {"error": "The daemon was idle while the server had it running this scan, and never reported how the scan ended", "phase": "Failed", "reason": "DaemonDroppedSession", "site_id": "b96af724-0f9c-4409-986d-90b1c2c124ff", "progress": 0, "warnings": [], "daemon_id": "d9503856-47aa-437a-a435-781c5c8682f1", "session_id": "27ff5779-08b0-4970-aebd-04649d27c725", "started_at": "2026-04-18T01:11:11.891664364Z", "finished_at": "2026-12-25T19:52:42.733265Z", "discovery_id": null, "daemon_version": "0.20.7", "discovery_type": {"type": "Network", "subnet_ids": null, "snmp_credentials": {"daemon_os": null, "ip_overrides": [], "default_credential": null, "default_credential_id": null}, "host_naming_fallback": "BestService"}, "last_update_at": "2026-12-25T19:52:42.315788Z", "hosts_discovered": null, "estimated_remaining_secs": null}}	{"type": "Network", "subnet_ids": null, "snmp_credentials": {"daemon_os": null, "ip_overrides": [], "default_credential": null, "default_credential_id": null}, "host_naming_fallback": "BestService"}	Network Discovery — My Site	2026-04-18 01:11:11.891664+00	2026-12-25 19:52:42.734846+00	0	f	[]
e841e8b0-54c4-4636-bbfc-968d6b57dc1b	b96af724-0f9c-4409-986d-90b1c2c124ff	d9503856-47aa-437a-a435-781c5c8682f1	{"type": "Historical", "results": {"error": "The daemon was idle while the server had it running this scan, and never reported how the scan ended", "phase": "Failed", "reason": "DaemonDroppedSession", "site_id": "b96af724-0f9c-4409-986d-90b1c2c124ff", "progress": 0, "warnings": [], "daemon_id": "d9503856-47aa-437a-a435-781c5c8682f1", "session_id": "5b19fece-cb82-45d8-a676-df53cc38a014", "started_at": "2026-03-05T07:51:18.972297767Z", "finished_at": "2026-12-25T19:52:40.830560Z", "discovery_id": null, "daemon_version": "0.20.0", "discovery_type": {"type": "SelfReport", "host_id": "a9590643-88e0-45c1-8420-738ed98070ba"}, "last_update_at": "2026-12-25T19:52:40.185972Z", "hosts_discovered": null, "estimated_remaining_secs": null}}	{"type": "SelfReport", "host_id": "a9590643-88e0-45c1-8420-738ed98070ba"}	Self Report — My Site	2026-03-05 07:51:18.972297+00	2026-12-25 19:52:40.832189+00	0	f	[]
5dda3351-f8eb-47ec-8f76-387d09f6a886	b96af724-0f9c-4409-986d-90b1c2c124ff	d9503856-47aa-437a-a435-781c5c8682f1	{"type": "Historical", "results": {"error": "The daemon was idle while the server had it running this scan, and never reported how the scan ended", "phase": "Failed", "reason": "DaemonDroppedSession", "site_id": "b96af724-0f9c-4409-986d-90b1c2c124ff", "progress": 0, "warnings": [], "daemon_id": "d9503856-47aa-437a-a435-781c5c8682f1", "session_id": "f2d5414b-3369-4280-929d-5422dd11a4b4", "started_at": "2026-03-05T07:51:15.755304284Z", "finished_at": "2026-12-25T19:52:40.833109Z", "discovery_id": null, "daemon_version": "0.20.0", "discovery_type": {"type": "SelfReport", "host_id": "8f6b3991-b3ef-4d1d-9708-d2f57289a34f"}, "last_update_at": "2026-12-25T19:52:40.172758Z", "hosts_discovered": null, "estimated_remaining_secs": null}}	{"type": "SelfReport", "host_id": "8f6b3991-b3ef-4d1d-9708-d2f57289a34f"}	Self Report — My Site	2026-03-05 07:51:15.755304+00	2026-12-25 19:52:40.834801+00	0	f	[]
b6c9e825-dbb6-49e6-adaf-8b46ea76ecc8	b96af724-0f9c-4409-986d-90b1c2c124ff	d9503856-47aa-437a-a435-781c5c8682f1	{"type": "Historical", "results": {"error": "The daemon was idle while the server had it running this scan, and never reported how the scan ended", "phase": "Failed", "reason": "DaemonDroppedSession", "site_id": "b96af724-0f9c-4409-986d-90b1c2c124ff", "progress": 0, "warnings": [], "daemon_id": "d9503856-47aa-437a-a435-781c5c8682f1", "session_id": "b64df0ca-f173-4ba8-a48b-edf7e372974a", "started_at": "2026-03-05T07:51:19.233086527Z", "finished_at": "2026-12-25T19:52:40.836045Z", "discovery_id": null, "daemon_version": "0.20.0", "discovery_type": {"type": "SelfReport", "host_id": "09900acc-93fd-4af9-8a9b-9f45ace7475c"}, "last_update_at": "2026-12-25T19:52:40.190505Z", "hosts_discovered": null, "estimated_remaining_secs": null}}	{"type": "SelfReport", "host_id": "09900acc-93fd-4af9-8a9b-9f45ace7475c"}	Self Report — My Site	2026-03-05 07:51:19.233086+00	2026-12-25 19:52:40.837672+00	0	f	[]
5d57dadb-e4b5-48ff-852e-93ec1631343e	b96af724-0f9c-4409-986d-90b1c2c124ff	d9503856-47aa-437a-a435-781c5c8682f1	{"type": "Historical", "results": {"error": "The daemon was idle while the server had it running this scan, and never reported how the scan ended", "phase": "Failed", "reason": "DaemonDroppedSession", "site_id": "b96af724-0f9c-4409-986d-90b1c2c124ff", "progress": 0, "warnings": [], "daemon_id": "d9503856-47aa-437a-a435-781c5c8682f1", "session_id": "a49f4dc9-0185-4793-9f4f-0843c7021f81", "started_at": "2026-03-08T06:54:18.293920451Z", "finished_at": "2026-12-25T19:52:40.838581Z", "discovery_id": null, "daemon_version": "0.20.0", "discovery_type": {"type": "Network", "subnet_ids": null, "snmp_credentials": {"daemon_os": null, "ip_overrides": [], "default_credential": null, "default_credential_id": null}, "host_naming_fallback": "BestService"}, "last_update_at": "2026-12-25T19:52:39.802184Z", "hosts_discovered": null, "estimated_remaining_secs": null}}	{"type": "Network", "subnet_ids": null, "snmp_credentials": {"daemon_os": null, "ip_overrides": [], "default_credential": null, "default_credential_id": null}, "host_naming_fallback": "BestService"}	Network Discovery — My Site	2026-03-08 06:54:18.29392+00	2026-12-25 19:52:40.840146+00	0	f	[]
17504419-6e54-42f7-b836-95e579ed51d0	b96af724-0f9c-4409-986d-90b1c2c124ff	d9503856-47aa-437a-a435-781c5c8682f1	{"type": "Historical", "results": {"error": "The daemon was idle while the server had it running this scan, and never reported how the scan ended", "phase": "Failed", "reason": "DaemonDroppedSession", "site_id": "b96af724-0f9c-4409-986d-90b1c2c124ff", "progress": 0, "warnings": [], "daemon_id": "d9503856-47aa-437a-a435-781c5c8682f1", "session_id": "11299ee7-3101-4bae-be7a-097db8407dd7", "started_at": "2026-01-23T03:48:00.568581680Z", "finished_at": "2026-12-25T19:52:41.517124Z", "discovery_id": null, "daemon_version": "0.19.1", "discovery_type": {"type": "Network", "subnet_ids": null, "snmp_credentials": {"daemon_os": null, "ip_overrides": [], "default_credential": null, "default_credential_id": null}, "host_naming_fallback": "BestService"}, "last_update_at": "2026-12-25T19:52:41.245667Z", "hosts_discovered": null, "estimated_remaining_secs": null}}	{"type": "Network", "subnet_ids": null, "snmp_credentials": {"daemon_os": null, "ip_overrides": [], "default_credential": null, "default_credential_id": null}, "host_naming_fallback": "BestService"}	Network Discovery — My Site	2026-01-23 03:48:00.568581+00	2026-12-25 19:52:41.518794+00	0	f	[]
db1b0c97-52fe-4724-8494-a525c2f4d0be	b96af724-0f9c-4409-986d-90b1c2c124ff	d9503856-47aa-437a-a435-781c5c8682f1	{"type": "Historical", "results": {"error": "The daemon was idle while the server had it running this scan, and never reported how the scan ended", "phase": "Failed", "reason": "DaemonDroppedSession", "site_id": "b96af724-0f9c-4409-986d-90b1c2c124ff", "progress": 0, "warnings": [], "daemon_id": "d9503856-47aa-437a-a435-781c5c8682f1", "session_id": "0073f594-456f-4861-8285-c8eb1345c48c", "started_at": "2026-10-25T01:45:04.782037127Z", "finished_at": "2026-12-25T19:52:41.862969Z", "discovery_id": null, "daemon_version": "0.14.14", "discovery_type": {"type": "Unified", "host_id": "2d0259ed-6b96-4930-847a-fa3ebdbf38a3", "subnet_ids": null, "scan_settings": {"arp_retries": null, "arp_rate_pps": null, "is_full_scan": false, "scan_rate_pps": null, "use_npcap_arp": false, "arp_scan_cutoff": null, "full_scan_interval": null, "port_scan_batch_size": null, "max_discovery_duration": null, "probe_raw_socket_ports": false, "trust_port_only_detections": false}, "host_naming_fallback": "BestService"}, "last_update_at": "2026-12-25T19:52:41.532719Z", "hosts_discovered": null, "estimated_remaining_secs": null}}	{"type": "Unified", "host_id": "2d0259ed-6b96-4930-847a-fa3ebdbf38a3", "subnet_ids": null, "scan_settings": {"arp_retries": null, "arp_rate_pps": null, "is_full_scan": false, "scan_rate_pps": null, "use_npcap_arp": false, "arp_scan_cutoff": null, "full_scan_interval": null, "port_scan_batch_size": null, "max_discovery_duration": null, "probe_raw_socket_ports": false, "trust_port_only_detections": false}, "host_naming_fallback": "BestService"}	Discovery	2026-10-25 01:45:04.782037+00	2026-12-25 19:52:41.864089+00	0	f	[]
8814db48-64b2-419c-82af-c6828a06ee5f	b96af724-0f9c-4409-986d-90b1c2c124ff	d9503856-47aa-437a-a435-781c5c8682f1	{"type": "Historical", "results": {"error": "The daemon was idle while the server had it running this scan, and never reported how the scan ended", "phase": "Failed", "reason": "DaemonDroppedSession", "site_id": "b96af724-0f9c-4409-986d-90b1c2c124ff", "progress": 0, "warnings": [], "daemon_id": "d9503856-47aa-437a-a435-781c5c8682f1", "session_id": "bfb7da47-98f1-4957-9f13-5b4f6f440e6a", "started_at": "2026-03-08T06:53:48.342722812Z", "finished_at": "2026-12-25T19:52:40.844836Z", "discovery_id": null, "daemon_version": "0.20.0", "discovery_type": {"type": "SelfReport", "host_id": "caeb1c88-3a79-4e24-8a5a-fedd841b3a98"}, "last_update_at": "2026-12-25T19:52:39.754751Z", "hosts_discovered": null, "estimated_remaining_secs": null}}	{"type": "SelfReport", "host_id": "caeb1c88-3a79-4e24-8a5a-fedd841b3a98"}	Self Report — My Site	2026-03-08 06:53:48.342722+00	2026-12-25 19:52:40.8464+00	0	f	[]
8e0243ff-c4c6-4b1a-b8b8-2b41dd55f4cb	b96af724-0f9c-4409-986d-90b1c2c124ff	d9503856-47aa-437a-a435-781c5c8682f1	{"type": "Historical", "results": {"error": "The daemon was idle while the server had it running this scan, and never reported how the scan ended", "phase": "Failed", "reason": "DaemonDroppedSession", "site_id": "b96af724-0f9c-4409-986d-90b1c2c124ff", "progress": 0, "warnings": [], "daemon_id": "d9503856-47aa-437a-a435-781c5c8682f1", "session_id": "3b0868af-d558-45e3-b688-2cf55472b6ee", "started_at": "2026-03-08T07:00:37.241241626Z", "finished_at": "2026-12-25T19:52:40.849900Z", "discovery_id": null, "daemon_version": "0.20.0", "discovery_type": {"type": "Network", "subnet_ids": null, "snmp_credentials": {"daemon_os": null, "ip_overrides": [], "default_credential": null, "default_credential_id": null}, "host_naming_fallback": "BestService"}, "last_update_at": "2026-12-25T19:52:39.806830Z", "hosts_discovered": null, "estimated_remaining_secs": null}}	{"type": "Network", "subnet_ids": null, "snmp_credentials": {"daemon_os": null, "ip_overrides": [], "default_credential": null, "default_credential_id": null}, "host_naming_fallback": "BestService"}	Network Discovery — My Site	2026-03-08 07:00:37.241241+00	2026-12-25 19:52:40.851686+00	0	f	[]
76bf3e92-46a6-4624-832c-78dac7d3caca	b96af724-0f9c-4409-986d-90b1c2c124ff	d9503856-47aa-437a-a435-781c5c8682f1	{"type": "Historical", "results": {"error": "The daemon was idle while the server had it running this scan, and never reported how the scan ended", "phase": "Failed", "reason": "DaemonDroppedSession", "site_id": "b96af724-0f9c-4409-986d-90b1c2c124ff", "progress": 0, "warnings": [], "daemon_id": "d9503856-47aa-437a-a435-781c5c8682f1", "session_id": "6808c839-ea5d-4f6e-9662-60f24a6dd0c7", "started_at": "2026-03-06T07:04:08.169432273Z", "finished_at": "2026-12-25T19:52:42.682724Z", "discovery_id": null, "daemon_version": "0.20.7", "discovery_type": {"type": "SelfReport", "host_id": "07ca9676-4995-4fd4-b0a3-c60b0b356658"}, "last_update_at": "2026-12-25T19:52:41.882944Z", "hosts_discovered": null, "estimated_remaining_secs": null}}	{"type": "SelfReport", "host_id": "07ca9676-4995-4fd4-b0a3-c60b0b356658"}	Self Report — My Site	2026-03-06 07:04:08.169432+00	2026-12-25 19:52:42.684559+00	0	f	[]
7e464c42-acf1-4145-9f38-28bfc5372adb	b96af724-0f9c-4409-986d-90b1c2c124ff	d9503856-47aa-437a-a435-781c5c8682f1	{"type": "Historical", "results": {"error": "The daemon was idle while the server had it running this scan, and never reported how the scan ended", "phase": "Failed", "reason": "DaemonDroppedSession", "site_id": "b96af724-0f9c-4409-986d-90b1c2c124ff", "progress": 0, "warnings": [], "daemon_id": "d9503856-47aa-437a-a435-781c5c8682f1", "session_id": "b18c8b1b-202b-4081-9911-d4f395fe9344", "started_at": "2026-10-27T05:03:46.928849924Z", "finished_at": "2026-12-25T19:52:45.254776Z", "discovery_id": null, "daemon_version": "0.17.21", "discovery_type": {"type": "Unified", "host_id": "8913babd-75d5-4960-a597-9eb267cea952", "subnet_ids": null, "scan_settings": {"arp_retries": null, "arp_rate_pps": null, "is_full_scan": false, "scan_rate_pps": null, "use_npcap_arp": false, "arp_scan_cutoff": null, "full_scan_interval": null, "port_scan_batch_size": null, "max_discovery_duration": null, "probe_raw_socket_ports": false, "trust_port_only_detections": false}, "host_naming_fallback": "BestService"}, "last_update_at": "2026-12-25T19:52:44.928868Z", "hosts_discovered": null, "estimated_remaining_secs": null}}	{"type": "Unified", "host_id": "8913babd-75d5-4960-a597-9eb267cea952", "subnet_ids": null, "scan_settings": {"arp_retries": null, "arp_rate_pps": null, "is_full_scan": false, "scan_rate_pps": null, "use_npcap_arp": false, "arp_scan_cutoff": null, "full_scan_interval": null, "port_scan_batch_size": null, "max_discovery_duration": null, "probe_raw_socket_ports": false, "trust_port_only_detections": false}, "host_naming_fallback": "BestService"}	Discovery	2026-10-27 05:03:46.928849+00	2026-12-25 19:52:45.255796+00	0	f	[]
56c39871-feed-4816-af4a-5df287ece86c	b96af724-0f9c-4409-986d-90b1c2c124ff	d9503856-47aa-437a-a435-781c5c8682f1	{"type": "Historical", "results": {"error": "The daemon was idle while the server had it running this scan, and never reported how the scan ended", "phase": "Failed", "reason": "DaemonDroppedSession", "site_id": "b96af724-0f9c-4409-986d-90b1c2c124ff", "progress": 0, "warnings": [], "daemon_id": "d9503856-47aa-437a-a435-781c5c8682f1", "session_id": "5d811057-9d57-4a37-997d-6d9ff0bde3f4", "started_at": "2026-10-05T14:20:20.057223827Z", "finished_at": "2026-12-25T19:52:45.608832Z", "discovery_id": null, "daemon_version": "0.17.2", "discovery_type": {"type": "Unified", "host_id": "a93aa532-b5e3-4e61-b44e-7701d1d5416b", "subnet_ids": null, "scan_settings": {"arp_retries": null, "arp_rate_pps": null, "is_full_scan": false, "scan_rate_pps": null, "use_npcap_arp": false, "arp_scan_cutoff": null, "full_scan_interval": null, "port_scan_batch_size": null, "max_discovery_duration": null, "probe_raw_socket_ports": false, "trust_port_only_detections": false}, "host_naming_fallback": "BestService"}, "last_update_at": "2026-12-25T19:52:45.328486Z", "hosts_discovered": null, "estimated_remaining_secs": null}}	{"type": "Unified", "host_id": "a93aa532-b5e3-4e61-b44e-7701d1d5416b", "subnet_ids": null, "scan_settings": {"arp_retries": null, "arp_rate_pps": null, "is_full_scan": false, "scan_rate_pps": null, "use_npcap_arp": false, "arp_scan_cutoff": null, "full_scan_interval": null, "port_scan_batch_size": null, "max_discovery_duration": null, "probe_raw_socket_ports": false, "trust_port_only_detections": false}, "host_naming_fallback": "BestService"}	Discovery	2026-10-05 14:20:20.057223+00	2026-12-25 19:52:45.609773+00	0	f	[]
3ca2ff9d-d86f-4fc6-8364-83490e80e5f2	b96af724-0f9c-4409-986d-90b1c2c124ff	d9503856-47aa-437a-a435-781c5c8682f1	{"type": "Historical", "results": {"error": "The daemon was idle while the server had it running this scan, and never reported how the scan ended", "phase": "Failed", "reason": "DaemonDroppedSession", "site_id": "b96af724-0f9c-4409-986d-90b1c2c124ff", "progress": 0, "warnings": [], "daemon_id": "d9503856-47aa-437a-a435-781c5c8682f1", "session_id": "e7c3d9e2-4cad-4942-98d6-ae6053485366", "started_at": "2026-03-11T06:19:24.616705132Z", "finished_at": "2026-12-25T19:52:49.400646Z", "discovery_id": null, "daemon_version": "0.14.3", "discovery_type": {"type": "SelfReport", "host_id": "8c99dc12-cae3-41f2-a550-be436a112a35"}, "last_update_at": "2026-12-25T19:52:49.115901Z", "hosts_discovered": null, "estimated_remaining_secs": null}}	{"type": "SelfReport", "host_id": "8c99dc12-cae3-41f2-a550-be436a112a35"}	Self Report — My Site	2026-03-11 06:19:24.616705+00	2026-12-25 19:52:49.402226+00	0	f	[]
ba75901b-94b7-4899-bfa4-81f1b7d71bd9	b96af724-0f9c-4409-986d-90b1c2c124ff	d9503856-47aa-437a-a435-781c5c8682f1	{"type": "Historical", "results": {"error": "The daemon was idle while the server had it running this scan, and never reported how the scan ended", "phase": "Failed", "reason": "DaemonDroppedSession", "site_id": "b96af724-0f9c-4409-986d-90b1c2c124ff", "progress": 0, "warnings": [], "daemon_id": "d9503856-47aa-437a-a435-781c5c8682f1", "session_id": "c8c6530c-aaff-4d7c-a872-ba4457906d77", "started_at": "2026-03-05T07:51:17.094072077Z", "finished_at": "2026-12-25T19:52:40.847462Z", "discovery_id": null, "daemon_version": "0.20.0", "discovery_type": {"type": "SelfReport", "host_id": "cc741d90-bcc0-4653-b38b-52b23f9e6a61"}, "last_update_at": "2026-12-25T19:52:40.181563Z", "hosts_discovered": null, "estimated_remaining_secs": null}}	{"type": "SelfReport", "host_id": "cc741d90-bcc0-4653-b38b-52b23f9e6a61"}	Self Report — My Site	2026-03-05 07:51:17.094072+00	2026-12-25 19:52:40.848991+00	0	f	[]
a393a556-4971-4ce8-a902-9f2f358c1176	b96af724-0f9c-4409-986d-90b1c2c124ff	d9503856-47aa-437a-a435-781c5c8682f1	{"type": "Historical", "results": {"error": "The daemon was idle while the server had it running this scan, and never reported how the scan ended", "phase": "Failed", "reason": "DaemonDroppedSession", "site_id": "b96af724-0f9c-4409-986d-90b1c2c124ff", "progress": 0, "warnings": [], "daemon_id": "d9503856-47aa-437a-a435-781c5c8682f1", "session_id": "fc2c9d94-6bde-41d6-90ea-8b1fae7bbc6c", "started_at": "2026-12-12T00:58:06.556117Z", "finished_at": "2026-12-25T19:52:44.916632Z", "discovery_id": null, "daemon_version": "0.19.3", "discovery_type": {"type": "Unified", "host_id": "1fabd929-1b0d-413e-b2b9-2533080ab2c5", "subnet_ids": null, "scan_settings": {"arp_retries": null, "arp_rate_pps": null, "is_full_scan": false, "scan_rate_pps": null, "use_npcap_arp": false, "arp_scan_cutoff": null, "full_scan_interval": null, "port_scan_batch_size": null, "max_discovery_duration": null, "probe_raw_socket_ports": false, "trust_port_only_detections": false}, "host_naming_fallback": "BestService"}, "last_update_at": "2026-12-25T19:52:44.584580Z", "hosts_discovered": null, "last_activity_at": "2026-12-12T00:58:06.556Z", "estimated_remaining_secs": null}}	{"type": "Unified", "host_id": "1fabd929-1b0d-413e-b2b9-2533080ab2c5", "subnet_ids": null, "scan_settings": {"arp_retries": null, "arp_rate_pps": null, "is_full_scan": false, "scan_rate_pps": null, "use_npcap_arp": false, "arp_scan_cutoff": null, "full_scan_interval": null, "port_scan_batch_size": null, "max_discovery_duration": null, "probe_raw_socket_ports": false, "trust_port_only_detections": false}, "host_naming_fallback": "BestService"}	Discovery	2026-12-12 00:58:06.556117+00	2026-12-25 19:52:44.917655+00	0	f	[]
6167c45c-1efa-40fd-bbd8-39ed5053e171	b96af724-0f9c-4409-986d-90b1c2c124ff	d9503856-47aa-437a-a435-781c5c8682f1	{"type": "Historical", "results": {"error": "The daemon was idle while the server had it running this scan, and never reported how the scan ended", "phase": "Failed", "reason": "DaemonDroppedSession", "site_id": "b96af724-0f9c-4409-986d-90b1c2c124ff", "progress": 0, "warnings": [], "daemon_id": "d9503856-47aa-437a-a435-781c5c8682f1", "session_id": "73503118-cf7f-4008-881e-7f39b457bf47", "started_at": "2026-07-01T17:49:57.001482027Z", "finished_at": "2026-12-25T19:52:46.086446Z", "discovery_id": null, "daemon_version": "0.17.1", "discovery_type": {"type": "Unified", "host_id": "e61c5740-38d0-46d2-a2d6-64ce68e6606f", "subnet_ids": null, "scan_settings": {"arp_retries": null, "arp_rate_pps": null, "is_full_scan": false, "scan_rate_pps": null, "use_npcap_arp": false, "arp_scan_cutoff": null, "full_scan_interval": null, "port_scan_batch_size": null, "max_discovery_duration": null, "probe_raw_socket_ports": false, "trust_port_only_detections": false}, "host_naming_fallback": "BestService"}, "last_update_at": "2026-12-25T19:52:45.800866Z", "hosts_discovered": null, "estimated_remaining_secs": null}}	{"type": "Unified", "host_id": "e61c5740-38d0-46d2-a2d6-64ce68e6606f", "subnet_ids": null, "scan_settings": {"arp_retries": null, "arp_rate_pps": null, "is_full_scan": false, "scan_rate_pps": null, "use_npcap_arp": false, "arp_scan_cutoff": null, "full_scan_interval": null, "port_scan_batch_size": null, "max_discovery_duration": null, "probe_raw_socket_ports": false, "trust_port_only_detections": false}, "host_naming_fallback": "BestService"}	Discovery	2026-07-01 17:49:57.001482+00	2026-12-25 19:52:46.087522+00	0	f	[]
9a741fae-5fc8-4ecf-9038-cde681a58c81	b96af724-0f9c-4409-986d-90b1c2c124ff	d9503856-47aa-437a-a435-781c5c8682f1	{"type": "Historical", "results": {"error": "The daemon was idle while the server had it running this scan, and never reported how the scan ended", "phase": "Failed", "reason": "DaemonDroppedSession", "site_id": "b96af724-0f9c-4409-986d-90b1c2c124ff", "progress": 0, "warnings": [], "daemon_id": "d9503856-47aa-437a-a435-781c5c8682f1", "session_id": "937bc019-8b5b-4d82-b8f2-134c36a700a8", "started_at": "2026-06-28T16:07:16.820412532Z", "finished_at": "2026-12-25T19:52:46.575298Z", "discovery_id": null, "daemon_version": "0.20.3", "discovery_type": {"type": "Unified", "host_id": "bb6764eb-c535-449f-90e5-a950f9304f32", "subnet_ids": null, "scan_settings": {"arp_retries": null, "arp_rate_pps": null, "is_full_scan": false, "scan_rate_pps": null, "use_npcap_arp": false, "arp_scan_cutoff": null, "full_scan_interval": null, "port_scan_batch_size": null, "max_discovery_duration": null, "probe_raw_socket_ports": false, "trust_port_only_detections": false}, "host_naming_fallback": "BestService"}, "last_update_at": "2026-12-25T19:52:46.309073Z", "hosts_discovered": null, "estimated_remaining_secs": null}}	{"type": "Unified", "host_id": "bb6764eb-c535-449f-90e5-a950f9304f32", "subnet_ids": null, "scan_settings": {"arp_retries": null, "arp_rate_pps": null, "is_full_scan": false, "scan_rate_pps": null, "use_npcap_arp": false, "arp_scan_cutoff": null, "full_scan_interval": null, "port_scan_batch_size": null, "max_discovery_duration": null, "probe_raw_socket_ports": false, "trust_port_only_detections": false}, "host_naming_fallback": "BestService"}	Discovery	2026-06-28 16:07:16.820412+00	2026-12-25 19:52:46.576435+00	0	f	[]
1e43f082-5b0b-491c-98ba-5748c5e8bc7f	b96af724-0f9c-4409-986d-90b1c2c124ff	d9503856-47aa-437a-a435-781c5c8682f1	{"type": "Historical", "results": {"error": "The daemon was idle while the server had it running this scan, and never reported how the scan ended", "phase": "Failed", "reason": "DaemonDroppedSession", "site_id": "b96af724-0f9c-4409-986d-90b1c2c124ff", "progress": 0, "warnings": [], "daemon_id": "d9503856-47aa-437a-a435-781c5c8682f1", "session_id": "44932e97-76ed-4c08-b694-4e6aa6bca1be", "started_at": "2026-03-05T09:33:11.114723268Z", "finished_at": "2026-12-25T19:52:49.417498Z", "discovery_id": null, "daemon_version": "0.14.3", "discovery_type": {"type": "Network", "subnet_ids": null, "snmp_credentials": {"daemon_os": null, "ip_overrides": [], "default_credential": null, "default_credential_id": null}, "host_naming_fallback": "BestService"}, "last_update_at": "2026-12-25T19:52:48.352902Z", "hosts_discovered": null, "estimated_remaining_secs": null}}	{"type": "Network", "subnet_ids": null, "snmp_credentials": {"daemon_os": null, "ip_overrides": [], "default_credential": null, "default_credential_id": null}, "host_naming_fallback": "BestService"}	Network Discovery — My Site	2026-03-05 09:33:11.114723+00	2026-12-25 19:52:49.418947+00	0	f	[]
43993e58-c6ee-45d8-8174-78ac44ba3cf3	b96af724-0f9c-4409-986d-90b1c2c124ff	d9503856-47aa-437a-a435-781c5c8682f1	{"type": "Historical", "results": {"error": "The daemon was idle while the server had it running this scan, and never reported how the scan ended", "phase": "Failed", "reason": "DaemonDroppedSession", "site_id": "b96af724-0f9c-4409-986d-90b1c2c124ff", "progress": 0, "warnings": [], "daemon_id": "d9503856-47aa-437a-a435-781c5c8682f1", "session_id": "a02baba2-d793-499f-a314-7dd54efbfc05", "started_at": "2026-11-14T15:19:01.111454Z", "finished_at": "2026-12-25T19:52:41.521060Z", "discovery_id": null, "daemon_version": "0.19.1", "discovery_type": {"type": "Unified", "host_id": "3806ccb4-5580-4e86-96d4-305bcc95aa18", "subnet_ids": null, "scan_settings": {"arp_retries": null, "arp_rate_pps": null, "is_full_scan": false, "scan_rate_pps": null, "use_npcap_arp": false, "arp_scan_cutoff": null, "full_scan_interval": null, "port_scan_batch_size": null, "max_discovery_duration": null, "probe_raw_socket_ports": false, "trust_port_only_detections": false}, "host_naming_fallback": "BestService"}, "last_update_at": "2026-12-25T19:52:40.873874Z", "hosts_discovered": null, "last_activity_at": "2026-11-14T15:19:01.111Z", "estimated_remaining_secs": null}}	{"type": "Unified", "host_id": "3806ccb4-5580-4e86-96d4-305bcc95aa18", "subnet_ids": null, "scan_settings": {"arp_retries": null, "arp_rate_pps": null, "is_full_scan": false, "scan_rate_pps": null, "use_npcap_arp": false, "arp_scan_cutoff": null, "full_scan_interval": null, "port_scan_batch_size": null, "max_discovery_duration": null, "probe_raw_socket_ports": false, "trust_port_only_detections": false}, "host_naming_fallback": "BestService"}	Discovery	2026-11-14 15:19:01.111454+00	2026-12-25 19:52:41.521986+00	0	f	[]
3efaff4d-6129-482f-a30d-b5544b1ec04d	b96af724-0f9c-4409-986d-90b1c2c124ff	d9503856-47aa-437a-a435-781c5c8682f1	{"type": "Historical", "results": {"error": "The daemon was idle while the server had it running this scan, and never reported how the scan ended", "phase": "Failed", "reason": "DaemonDroppedSession", "site_id": "b96af724-0f9c-4409-986d-90b1c2c124ff", "progress": 0, "warnings": [], "daemon_id": "d9503856-47aa-437a-a435-781c5c8682f1", "session_id": "cd493a46-8909-4378-b924-ae1650a0f5af", "started_at": "2026-03-26T01:31:45.021343211Z", "finished_at": "2026-12-25T19:52:44.554004Z", "discovery_id": null, "daemon_version": "0.20.5", "discovery_type": {"type": "Unified", "host_id": "711a5546-8640-4ee2-bf0b-8b268c4e2044", "subnet_ids": null, "scan_settings": {"arp_retries": null, "arp_rate_pps": null, "is_full_scan": false, "scan_rate_pps": null, "use_npcap_arp": false, "arp_scan_cutoff": null, "full_scan_interval": null, "port_scan_batch_size": null, "max_discovery_duration": null, "probe_raw_socket_ports": false, "trust_port_only_detections": false}, "host_naming_fallback": "BestService"}, "last_update_at": "2026-12-25T19:52:43.802827Z", "hosts_discovered": null, "estimated_remaining_secs": null}}	{"type": "Unified", "host_id": "711a5546-8640-4ee2-bf0b-8b268c4e2044", "subnet_ids": null, "scan_settings": {"arp_retries": null, "arp_rate_pps": null, "is_full_scan": false, "scan_rate_pps": null, "use_npcap_arp": false, "arp_scan_cutoff": null, "full_scan_interval": null, "port_scan_batch_size": null, "max_discovery_duration": null, "probe_raw_socket_ports": false, "trust_port_only_detections": false}, "host_naming_fallback": "BestService"}	Discovery	2026-03-26 01:31:45.021343+00	2026-12-25 19:52:44.555076+00	0	f	[]
ae8ae066-b1d2-4f7c-92bb-4a895ea94a38	b96af724-0f9c-4409-986d-90b1c2c124ff	d9503856-47aa-437a-a435-781c5c8682f1	{"type": "Historical", "results": {"error": "The daemon was idle while the server had it running this scan, and never reported how the scan ended", "phase": "Failed", "reason": "DaemonDroppedSession", "site_id": "b96af724-0f9c-4409-986d-90b1c2c124ff", "progress": 0, "warnings": [], "daemon_id": "d9503856-47aa-437a-a435-781c5c8682f1", "session_id": "ef1a4d64-afd3-4762-b6ae-2ff80e8dbc2f", "started_at": "2026-03-26T01:38:51.825984709Z", "finished_at": "2026-12-25T19:52:44.560796Z", "discovery_id": null, "daemon_version": "0.20.5", "discovery_type": {"type": "Unified", "host_id": "9eae46ea-5edb-41bd-9955-7134bd96e594", "subnet_ids": null, "scan_settings": {"arp_retries": null, "arp_rate_pps": null, "is_full_scan": false, "scan_rate_pps": null, "use_npcap_arp": false, "arp_scan_cutoff": null, "full_scan_interval": null, "port_scan_batch_size": null, "max_discovery_duration": null, "probe_raw_socket_ports": false, "trust_port_only_detections": false}, "host_naming_fallback": "BestService"}, "last_update_at": "2026-12-25T19:52:43.892625Z", "hosts_discovered": null, "estimated_remaining_secs": null}}	{"type": "Unified", "host_id": "9eae46ea-5edb-41bd-9955-7134bd96e594", "subnet_ids": null, "scan_settings": {"arp_retries": null, "arp_rate_pps": null, "is_full_scan": false, "scan_rate_pps": null, "use_npcap_arp": false, "arp_scan_cutoff": null, "full_scan_interval": null, "port_scan_batch_size": null, "max_discovery_duration": null, "probe_raw_socket_ports": false, "trust_port_only_detections": false}, "host_naming_fallback": "BestService"}	Discovery	2026-03-26 01:38:51.825984+00	2026-12-25 19:52:44.561726+00	0	f	[]
e8dce3c2-3378-4f2a-ba09-6ab1699b5132	b96af724-0f9c-4409-986d-90b1c2c124ff	d9503856-47aa-437a-a435-781c5c8682f1	{"type": "Historical", "results": {"error": "The daemon was idle while the server had it running this scan, and never reported how the scan ended", "phase": "Failed", "reason": "DaemonDroppedSession", "site_id": "b96af724-0f9c-4409-986d-90b1c2c124ff", "progress": 0, "warnings": [], "daemon_id": "d9503856-47aa-437a-a435-781c5c8682f1", "session_id": "b049b806-80fc-4dc5-9400-f19f9a9857ff", "started_at": "2026-07-01T17:49:54.577783598Z", "finished_at": "2026-12-25T19:52:46.095308Z", "discovery_id": null, "daemon_version": "0.17.1", "discovery_type": {"type": "Unified", "host_id": "37d3a1d8-b76b-4e2e-96e0-74362358f4f4", "subnet_ids": null, "scan_settings": {"arp_retries": null, "arp_rate_pps": null, "is_full_scan": false, "scan_rate_pps": null, "use_npcap_arp": false, "arp_scan_cutoff": null, "full_scan_interval": null, "port_scan_batch_size": null, "max_discovery_duration": null, "probe_raw_socket_ports": false, "trust_port_only_detections": false}, "host_naming_fallback": "BestService"}, "last_update_at": "2026-12-25T19:52:45.761185Z", "hosts_discovered": null, "estimated_remaining_secs": null}}	{"type": "Unified", "host_id": "37d3a1d8-b76b-4e2e-96e0-74362358f4f4", "subnet_ids": null, "scan_settings": {"arp_retries": null, "arp_rate_pps": null, "is_full_scan": false, "scan_rate_pps": null, "use_npcap_arp": false, "arp_scan_cutoff": null, "full_scan_interval": null, "port_scan_batch_size": null, "max_discovery_duration": null, "probe_raw_socket_ports": false, "trust_port_only_detections": false}, "host_naming_fallback": "BestService"}	Discovery	2026-07-01 17:49:54.577783+00	2026-12-25 19:52:46.096277+00	0	f	[]
e30008b3-ce33-48ae-9cb8-a0ec51e38377	b96af724-0f9c-4409-986d-90b1c2c124ff	d9503856-47aa-437a-a435-781c5c8682f1	{"type": "Historical", "results": {"error": "The daemon was idle while the server had it running this scan, and never reported how the scan ended", "phase": "Failed", "reason": "DaemonDroppedSession", "site_id": "b96af724-0f9c-4409-986d-90b1c2c124ff", "progress": 0, "warnings": [], "daemon_id": "d9503856-47aa-437a-a435-781c5c8682f1", "session_id": "a1b350a1-59b8-4caf-ae55-c9f3f8ca89fb", "started_at": "2026-03-05T09:32:41.117544068Z", "finished_at": "2026-12-25T19:52:49.411440Z", "discovery_id": null, "daemon_version": "0.14.3", "discovery_type": {"type": "SelfReport", "host_id": "2a76c091-9847-4916-bc73-8668758f6f7d"}, "last_update_at": "2026-12-25T19:52:48.310890Z", "hosts_discovered": null, "estimated_remaining_secs": null}}	{"type": "SelfReport", "host_id": "2a76c091-9847-4916-bc73-8668758f6f7d"}	Self Report — My Site	2026-03-05 09:32:41.117544+00	2026-12-25 19:52:49.41298+00	0	f	[]
5d6a0388-6a2c-4e8c-b430-722dad5d25fe	b96af724-0f9c-4409-986d-90b1c2c124ff	d9503856-47aa-437a-a435-781c5c8682f1	{"type": "Historical", "results": {"error": "The daemon was idle while the server had it running this scan, and never reported how the scan ended", "phase": "Failed", "reason": "DaemonDroppedSession", "site_id": "b96af724-0f9c-4409-986d-90b1c2c124ff", "progress": 0, "warnings": [], "daemon_id": "d9503856-47aa-437a-a435-781c5c8682f1", "session_id": "d2c685dd-56ad-4d49-9d36-c64b0483a15a", "started_at": "2026-04-18T01:11:18.269780388Z", "finished_at": "2026-12-25T19:52:42.685657Z", "discovery_id": null, "daemon_version": "0.20.7", "discovery_type": {"type": "Unified", "host_id": "5a5b21eb-2566-4e13-83d8-00cb2675bde6", "subnet_ids": null, "scan_settings": {"arp_retries": null, "arp_rate_pps": null, "is_full_scan": false, "scan_rate_pps": null, "use_npcap_arp": false, "arp_scan_cutoff": null, "full_scan_interval": null, "port_scan_batch_size": null, "max_discovery_duration": null, "probe_raw_socket_ports": false, "trust_port_only_detections": false}, "host_naming_fallback": "BestService"}, "last_update_at": "2026-12-25T19:52:42.410489Z", "hosts_discovered": null, "estimated_remaining_secs": null}}	{"type": "Unified", "host_id": "5a5b21eb-2566-4e13-83d8-00cb2675bde6", "subnet_ids": null, "scan_settings": {"arp_retries": null, "arp_rate_pps": null, "is_full_scan": false, "scan_rate_pps": null, "use_npcap_arp": false, "arp_scan_cutoff": null, "full_scan_interval": null, "port_scan_batch_size": null, "max_discovery_duration": null, "probe_raw_socket_ports": false, "trust_port_only_detections": false}, "host_naming_fallback": "BestService"}	Discovery	2026-04-18 01:11:18.26978+00	2026-12-25 19:52:42.686638+00	0	f	[]
71f655fb-6ef7-4e03-9ae3-aa2f97bdd49c	b96af724-0f9c-4409-986d-90b1c2c124ff	d9503856-47aa-437a-a435-781c5c8682f1	{"type": "Historical", "results": {"error": "The daemon was idle while the server had it running this scan, and never reported how the scan ended", "phase": "Failed", "reason": "DaemonDroppedSession", "site_id": "b96af724-0f9c-4409-986d-90b1c2c124ff", "progress": 0, "warnings": [], "daemon_id": "d9503856-47aa-437a-a435-781c5c8682f1", "session_id": "4273fe18-d031-4977-950e-ad5a49d2ea8e", "started_at": "2026-04-18T01:11:16.182328068Z", "finished_at": "2026-12-25T19:52:42.740259Z", "discovery_id": null, "daemon_version": "0.20.7", "discovery_type": {"type": "Network", "subnet_ids": null, "snmp_credentials": {"daemon_os": null, "ip_overrides": [], "default_credential": null, "default_credential_id": null}, "host_naming_fallback": "BestService"}, "last_update_at": "2026-12-25T19:52:42.378933Z", "hosts_discovered": null, "estimated_remaining_secs": null}}	{"type": "Network", "subnet_ids": null, "snmp_credentials": {"daemon_os": null, "ip_overrides": [], "default_credential": null, "default_credential_id": null}, "host_naming_fallback": "BestService"}	Network Discovery — My Site	2026-04-18 01:11:16.182328+00	2026-12-25 19:52:42.741991+00	0	f	[]
acc45ebc-7d48-4005-addd-b7edf18688fa	b96af724-0f9c-4409-986d-90b1c2c124ff	d9503856-47aa-437a-a435-781c5c8682f1	{"type": "Historical", "results": {"error": "The daemon was idle while the server had it running this scan, and never reported how the scan ended", "phase": "Failed", "reason": "DaemonDroppedSession", "site_id": "b96af724-0f9c-4409-986d-90b1c2c124ff", "progress": 0, "warnings": [], "daemon_id": "d9503856-47aa-437a-a435-781c5c8682f1", "session_id": "9dc720f8-1115-45ea-8b6d-f2e58154594d", "started_at": "2026-04-18T01:07:01.115515322Z", "finished_at": "2026-12-25T19:52:42.747111Z", "discovery_id": null, "daemon_version": "0.20.7", "discovery_type": {"type": "Unified", "host_id": "1ce3a67d-4aeb-485a-9976-c67c4801fd30", "subnet_ids": null, "scan_settings": {"arp_retries": null, "arp_rate_pps": null, "is_full_scan": false, "scan_rate_pps": null, "use_npcap_arp": false, "arp_scan_cutoff": null, "full_scan_interval": null, "port_scan_batch_size": null, "max_discovery_duration": null, "probe_raw_socket_ports": false, "trust_port_only_detections": false}, "host_naming_fallback": "BestService"}, "last_update_at": "2026-12-25T19:52:42.242441Z", "hosts_discovered": null, "estimated_remaining_secs": null}}	{"type": "Unified", "host_id": "1ce3a67d-4aeb-485a-9976-c67c4801fd30", "subnet_ids": null, "scan_settings": {"arp_retries": null, "arp_rate_pps": null, "is_full_scan": false, "scan_rate_pps": null, "use_npcap_arp": false, "arp_scan_cutoff": null, "full_scan_interval": null, "port_scan_batch_size": null, "max_discovery_duration": null, "probe_raw_socket_ports": false, "trust_port_only_detections": false}, "host_naming_fallback": "BestService"}	Discovery	2026-04-18 01:07:01.115515+00	2026-12-25 19:52:42.748076+00	0	f	[]
5317de84-27a4-4ee1-bae8-41eb1a4aeb59	b96af724-0f9c-4409-986d-90b1c2c124ff	d9503856-47aa-437a-a435-781c5c8682f1	{"type": "Historical", "results": {"error": "The daemon was idle while the server had it running this scan, and never reported how the scan ended", "phase": "Failed", "reason": "DaemonDroppedSession", "site_id": "b96af724-0f9c-4409-986d-90b1c2c124ff", "progress": 0, "warnings": [], "daemon_id": "d9503856-47aa-437a-a435-781c5c8682f1", "session_id": "34fe487d-22ef-418c-9099-42fa3376ded0", "started_at": "2026-04-18T01:08:24.495832378Z", "finished_at": "2026-12-25T19:52:42.753322Z", "discovery_id": null, "daemon_version": "0.20.7", "discovery_type": {"type": "Unified", "host_id": "e9d19327-eb77-47c7-85d4-e590c7aa90a1", "subnet_ids": null, "scan_settings": {"arp_retries": null, "arp_rate_pps": null, "is_full_scan": false, "scan_rate_pps": null, "use_npcap_arp": false, "arp_scan_cutoff": null, "full_scan_interval": null, "port_scan_batch_size": null, "max_discovery_duration": null, "probe_raw_socket_ports": false, "trust_port_only_detections": false}, "host_naming_fallback": "BestService"}, "last_update_at": "2026-12-25T19:52:42.280868Z", "hosts_discovered": null, "estimated_remaining_secs": null}}	{"type": "Unified", "host_id": "e9d19327-eb77-47c7-85d4-e590c7aa90a1", "subnet_ids": null, "scan_settings": {"arp_retries": null, "arp_rate_pps": null, "is_full_scan": false, "scan_rate_pps": null, "use_npcap_arp": false, "arp_scan_cutoff": null, "full_scan_interval": null, "port_scan_batch_size": null, "max_discovery_duration": null, "probe_raw_socket_ports": false, "trust_port_only_detections": false}, "host_naming_fallback": "BestService"}	Discovery	2026-04-18 01:08:24.495832+00	2026-12-25 19:52:42.75421+00	0	f	[]
4a6174be-bf80-47ca-aeb2-c66a3242277e	b96af724-0f9c-4409-986d-90b1c2c124ff	d9503856-47aa-437a-a435-781c5c8682f1	{"type": "Historical", "results": {"error": "The daemon was idle while the server had it running this scan, and never reported how the scan ended", "phase": "Failed", "reason": "DaemonDroppedSession", "site_id": "b96af724-0f9c-4409-986d-90b1c2c124ff", "progress": 0, "warnings": [], "daemon_id": "d9503856-47aa-437a-a435-781c5c8682f1", "session_id": "06b60ebf-9743-49c2-ad6e-01b63ce2f245", "started_at": "2026-12-24T03:43:40.212522Z", "finished_at": "2026-12-25T19:52:43.095527Z", "discovery_id": null, "daemon_version": "0.13.6", "discovery_type": {"type": "Unified", "host_id": "d4aae110-dfe5-43a7-a1f0-83ab84fc2616", "subnet_ids": null, "scan_settings": {"arp_retries": null, "arp_rate_pps": null, "is_full_scan": false, "scan_rate_pps": null, "use_npcap_arp": false, "arp_scan_cutoff": null, "full_scan_interval": null, "port_scan_batch_size": null, "max_discovery_duration": null, "probe_raw_socket_ports": false, "trust_port_only_detections": false}, "host_naming_fallback": "BestService"}, "last_update_at": "2026-12-25T19:52:42.780137Z", "hosts_discovered": null, "last_activity_at": "2026-12-24T03:43:40.212Z", "estimated_remaining_secs": null}}	{"type": "Unified", "host_id": "d4aae110-dfe5-43a7-a1f0-83ab84fc2616", "subnet_ids": null, "scan_settings": {"arp_retries": null, "arp_rate_pps": null, "is_full_scan": false, "scan_rate_pps": null, "use_npcap_arp": false, "arp_scan_cutoff": null, "full_scan_interval": null, "port_scan_batch_size": null, "max_discovery_duration": null, "probe_raw_socket_ports": false, "trust_port_only_detections": false}, "host_naming_fallback": "BestService"}	Discovery	2026-12-24 03:43:40.212522+00	2026-12-25 19:52:43.096565+00	0	f	[]
6056dfc2-1d57-4a3d-be6d-b6f9ee3e232e	b96af724-0f9c-4409-986d-90b1c2c124ff	d9503856-47aa-437a-a435-781c5c8682f1	{"type": "Historical", "results": {"error": "The daemon was idle while the server had it running this scan, and never reported how the scan ended", "phase": "Failed", "reason": "DaemonDroppedSession", "site_id": "b96af724-0f9c-4409-986d-90b1c2c124ff", "progress": 0, "warnings": [], "daemon_id": "d9503856-47aa-437a-a435-781c5c8682f1", "session_id": "857fbace-0358-4642-8ca0-b14bb999f353", "started_at": "2026-04-18T01:11:15.366415752Z", "finished_at": "2026-12-25T19:52:42.688655Z", "discovery_id": null, "daemon_version": "0.20.7", "discovery_type": {"type": "Network", "subnet_ids": null, "snmp_credentials": {"daemon_os": null, "ip_overrides": [], "default_credential": null, "default_credential_id": null}, "host_naming_fallback": "BestService"}, "last_update_at": "2026-12-25T19:52:42.365178Z", "hosts_discovered": null, "estimated_remaining_secs": null}}	{"type": "Network", "subnet_ids": null, "snmp_credentials": {"daemon_os": null, "ip_overrides": [], "default_credential": null, "default_credential_id": null}, "host_naming_fallback": "BestService"}	Network Discovery — My Site	2026-04-18 01:11:15.366415+00	2026-12-25 19:52:42.69043+00	0	f	[]
7957313d-4bb8-48e8-895d-16f95389e3c7	b96af724-0f9c-4409-986d-90b1c2c124ff	d9503856-47aa-437a-a435-781c5c8682f1	{"type": "Historical", "results": {"error": "The daemon was idle while the server had it running this scan, and never reported how the scan ended", "phase": "Failed", "reason": "DaemonDroppedSession", "site_id": "b96af724-0f9c-4409-986d-90b1c2c124ff", "progress": 0, "warnings": [], "daemon_id": "d9503856-47aa-437a-a435-781c5c8682f1", "session_id": "d2b26f9b-0329-4191-8a60-58cf3c796dba", "started_at": "2026-04-18T01:11:11.423409541Z", "finished_at": "2026-12-25T19:52:42.696019Z", "discovery_id": null, "daemon_version": "0.20.7", "discovery_type": {"type": "Unified", "host_id": "9f1349e1-04dc-47e8-9a78-0c483e2a16a6", "subnet_ids": null, "scan_settings": {"arp_retries": null, "arp_rate_pps": null, "is_full_scan": false, "scan_rate_pps": null, "use_npcap_arp": false, "arp_scan_cutoff": null, "full_scan_interval": null, "port_scan_batch_size": null, "max_discovery_duration": null, "probe_raw_socket_ports": false, "trust_port_only_detections": false}, "host_naming_fallback": "BestService"}, "last_update_at": "2026-12-25T19:52:42.306664Z", "hosts_discovered": null, "estimated_remaining_secs": null}}	{"type": "Unified", "host_id": "9f1349e1-04dc-47e8-9a78-0c483e2a16a6", "subnet_ids": null, "scan_settings": {"arp_retries": null, "arp_rate_pps": null, "is_full_scan": false, "scan_rate_pps": null, "use_npcap_arp": false, "arp_scan_cutoff": null, "full_scan_interval": null, "port_scan_batch_size": null, "max_discovery_duration": null, "probe_raw_socket_ports": false, "trust_port_only_detections": false}, "host_naming_fallback": "BestService"}	Discovery	2026-04-18 01:11:11.423409+00	2026-12-25 19:52:42.696982+00	0	f	[]
8fac859d-98a3-4f0e-8092-167ddfbb1fec	b96af724-0f9c-4409-986d-90b1c2c124ff	d9503856-47aa-437a-a435-781c5c8682f1	{"type": "Historical", "results": {"error": "The daemon was idle while the server had it running this scan, and never reported how the scan ended", "phase": "Failed", "reason": "DaemonDroppedSession", "site_id": "b96af724-0f9c-4409-986d-90b1c2c124ff", "progress": 0, "warnings": [], "daemon_id": "d9503856-47aa-437a-a435-781c5c8682f1", "session_id": "71cbed11-9ec5-4ae6-a3ce-3767032c2ab8", "started_at": "2026-04-17T22:09:29.738977360Z", "finished_at": "2026-12-25T19:52:42.702325Z", "discovery_id": null, "daemon_version": "0.20.7", "discovery_type": {"type": "Unified", "host_id": "e4ddba2b-4c4f-4f89-a625-8f3f022d7581", "subnet_ids": null, "scan_settings": {"arp_retries": null, "arp_rate_pps": null, "is_full_scan": false, "scan_rate_pps": null, "use_npcap_arp": false, "arp_scan_cutoff": null, "full_scan_interval": null, "port_scan_batch_size": null, "max_discovery_duration": null, "probe_raw_socket_ports": false, "trust_port_only_detections": false}, "host_naming_fallback": "BestService"}, "last_update_at": "2026-12-25T19:52:42.285306Z", "hosts_discovered": null, "estimated_remaining_secs": null}}	{"type": "Unified", "host_id": "e4ddba2b-4c4f-4f89-a625-8f3f022d7581", "subnet_ids": null, "scan_settings": {"arp_retries": null, "arp_rate_pps": null, "is_full_scan": false, "scan_rate_pps": null, "use_npcap_arp": false, "arp_scan_cutoff": null, "full_scan_interval": null, "port_scan_batch_size": null, "max_discovery_duration": null, "probe_raw_socket_ports": false, "trust_port_only_detections": false}, "host_naming_fallback": "BestService"}	Discovery	2026-04-17 22:09:29.738977+00	2026-12-25 19:52:42.703283+00	0	f	[]
ba1f4ea0-7139-4ccb-ba71-0f1aa349d848	b96af724-0f9c-4409-986d-90b1c2c124ff	d9503856-47aa-437a-a435-781c5c8682f1	{"type": "Historical", "results": {"error": "The daemon was idle while the server had it running this scan, and never reported how the scan ended", "phase": "Failed", "reason": "DaemonDroppedSession", "site_id": "b96af724-0f9c-4409-986d-90b1c2c124ff", "progress": 0, "warnings": [], "daemon_id": "d9503856-47aa-437a-a435-781c5c8682f1", "session_id": "df1323db-2f1d-4090-bd79-58d04eee33c1", "started_at": "2026-04-18T01:11:16.011978400Z", "finished_at": "2026-12-25T19:52:42.708872Z", "discovery_id": null, "daemon_version": "0.20.7", "discovery_type": {"type": "Unified", "host_id": "a6d5229d-0b50-4243-a00d-c3d95bb17a36", "subnet_ids": null, "scan_settings": {"arp_retries": null, "arp_rate_pps": null, "is_full_scan": false, "scan_rate_pps": null, "use_npcap_arp": false, "arp_scan_cutoff": null, "full_scan_interval": null, "port_scan_batch_size": null, "max_discovery_duration": null, "probe_raw_socket_ports": false, "trust_port_only_detections": false}, "host_naming_fallback": "BestService"}, "last_update_at": "2026-12-25T19:52:42.374256Z", "hosts_discovered": null, "estimated_remaining_secs": null}}	{"type": "Unified", "host_id": "a6d5229d-0b50-4243-a00d-c3d95bb17a36", "subnet_ids": null, "scan_settings": {"arp_retries": null, "arp_rate_pps": null, "is_full_scan": false, "scan_rate_pps": null, "use_npcap_arp": false, "arp_scan_cutoff": null, "full_scan_interval": null, "port_scan_batch_size": null, "max_discovery_duration": null, "probe_raw_socket_ports": false, "trust_port_only_detections": false}, "host_naming_fallback": "BestService"}	Discovery	2026-04-18 01:11:16.011978+00	2026-12-25 19:52:42.70979+00	0	f	[]
89db0692-6768-43b4-97e3-4092974e4192	b96af724-0f9c-4409-986d-90b1c2c124ff	d9503856-47aa-437a-a435-781c5c8682f1	{"type": "Historical", "results": {"error": "The daemon was idle while the server had it running this scan, and never reported how the scan ended", "phase": "Failed", "reason": "DaemonDroppedSession", "site_id": "b96af724-0f9c-4409-986d-90b1c2c124ff", "progress": 0, "warnings": [], "daemon_id": "d9503856-47aa-437a-a435-781c5c8682f1", "session_id": "6465c546-3856-4e33-9cd0-5b8a8d99d55b", "started_at": "2026-04-18T01:11:13.585680978Z", "finished_at": "2026-12-25T19:52:42.727268Z", "discovery_id": null, "daemon_version": "0.20.7", "discovery_type": {"type": "Unified", "host_id": "5ef6e4af-f8ab-48d8-9b0e-6f4b93a49ef0", "subnet_ids": null, "scan_settings": {"arp_retries": null, "arp_rate_pps": null, "is_full_scan": false, "scan_rate_pps": null, "use_npcap_arp": false, "arp_scan_cutoff": null, "full_scan_interval": null, "port_scan_batch_size": null, "max_discovery_duration": null, "probe_raw_socket_ports": false, "trust_port_only_detections": false}, "host_naming_fallback": "BestService"}, "last_update_at": "2026-12-25T19:52:42.338223Z", "hosts_discovered": null, "estimated_remaining_secs": null}}	{"type": "Unified", "host_id": "5ef6e4af-f8ab-48d8-9b0e-6f4b93a49ef0", "subnet_ids": null, "scan_settings": {"arp_retries": null, "arp_rate_pps": null, "is_full_scan": false, "scan_rate_pps": null, "use_npcap_arp": false, "arp_scan_cutoff": null, "full_scan_interval": null, "port_scan_batch_size": null, "max_discovery_duration": null, "probe_raw_socket_ports": false, "trust_port_only_detections": false}, "host_naming_fallback": "BestService"}	Discovery	2026-04-18 01:11:13.58568+00	2026-12-25 19:52:42.728178+00	0	f	[]
56d6d80b-0602-497e-91aa-541ccb4db74e	b96af724-0f9c-4409-986d-90b1c2c124ff	d9503856-47aa-437a-a435-781c5c8682f1	{"type": "Historical", "results": {"error": "The daemon was idle while the server had it running this scan, and never reported how the scan ended", "phase": "Failed", "reason": "DaemonDroppedSession", "site_id": "b96af724-0f9c-4409-986d-90b1c2c124ff", "progress": 0, "warnings": [], "daemon_id": "d9503856-47aa-437a-a435-781c5c8682f1", "session_id": "bbe36108-56c4-4d82-9087-e577842ff202", "started_at": "2026-04-18T01:11:12.435139092Z", "finished_at": "2026-12-25T19:52:42.692385Z", "discovery_id": null, "daemon_version": "0.20.7", "discovery_type": {"type": "Network", "subnet_ids": null, "snmp_credentials": {"daemon_os": null, "ip_overrides": [], "default_credential": null, "default_credential_id": null}, "host_naming_fallback": "BestService"}, "last_update_at": "2026-12-25T19:52:42.324766Z", "hosts_discovered": null, "estimated_remaining_secs": null}}	{"type": "Network", "subnet_ids": null, "snmp_credentials": {"daemon_os": null, "ip_overrides": [], "default_credential": null, "default_credential_id": null}, "host_naming_fallback": "BestService"}	Network Discovery — My Site	2026-04-18 01:11:12.435139+00	2026-12-25 19:52:42.693994+00	0	f	[]
34726fd2-2a01-47ed-817d-1c542641fdaf	b96af724-0f9c-4409-986d-90b1c2c124ff	d9503856-47aa-437a-a435-781c5c8682f1	{"type": "Historical", "results": {"error": "The daemon was idle while the server had it running this scan, and never reported how the scan ended", "phase": "Failed", "reason": "DaemonDroppedSession", "site_id": "b96af724-0f9c-4409-986d-90b1c2c124ff", "progress": 0, "warnings": [], "daemon_id": "d9503856-47aa-437a-a435-781c5c8682f1", "session_id": "59fba01e-fefd-4c66-9ef2-a85c0e76a811", "started_at": "2026-04-18T01:11:12.160794534Z", "finished_at": "2026-12-25T19:52:42.698925Z", "discovery_id": null, "daemon_version": "0.20.7", "discovery_type": {"type": "Network", "subnet_ids": null, "snmp_credentials": {"daemon_os": null, "ip_overrides": [], "default_credential": null, "default_credential_id": null}, "host_naming_fallback": "BestService"}, "last_update_at": "2026-12-25T19:52:42.320417Z", "hosts_discovered": null, "estimated_remaining_secs": null}}	{"type": "Network", "subnet_ids": null, "snmp_credentials": {"daemon_os": null, "ip_overrides": [], "default_credential": null, "default_credential_id": null}, "host_naming_fallback": "BestService"}	Network Discovery — My Site	2026-04-18 01:11:12.160794+00	2026-12-25 19:52:42.700492+00	0	f	[]
9235496a-3e71-424e-bda5-e9097d85433c	b96af724-0f9c-4409-986d-90b1c2c124ff	d9503856-47aa-437a-a435-781c5c8682f1	{"type": "Historical", "results": {"error": "The daemon was idle while the server had it running this scan, and never reported how the scan ended", "phase": "Failed", "reason": "DaemonDroppedSession", "site_id": "b96af724-0f9c-4409-986d-90b1c2c124ff", "progress": 0, "warnings": [], "daemon_id": "d9503856-47aa-437a-a435-781c5c8682f1", "session_id": "969d115c-0112-4ba3-8757-bb1ece340112", "started_at": "2026-04-18T01:11:17.083410573Z", "finished_at": "2026-12-25T19:52:42.705229Z", "discovery_id": null, "daemon_version": "0.20.7", "discovery_type": {"type": "Network", "subnet_ids": null, "snmp_credentials": {"daemon_os": null, "ip_overrides": [], "default_credential": null, "default_credential_id": null}, "host_naming_fallback": "BestService"}, "last_update_at": "2026-12-25T19:52:42.392261Z", "hosts_discovered": null, "estimated_remaining_secs": null}}	{"type": "Network", "subnet_ids": null, "snmp_credentials": {"daemon_os": null, "ip_overrides": [], "default_credential": null, "default_credential_id": null}, "host_naming_fallback": "BestService"}	Network Discovery — My Site	2026-04-18 01:11:17.08341+00	2026-12-25 19:52:42.707014+00	0	f	[]
170b6771-a18a-4a96-9ef8-65015eababfa	b96af724-0f9c-4409-986d-90b1c2c124ff	d9503856-47aa-437a-a435-781c5c8682f1	{"type": "Historical", "results": {"error": "The daemon was idle while the server had it running this scan, and never reported how the scan ended", "phase": "Failed", "reason": "DaemonDroppedSession", "site_id": "b96af724-0f9c-4409-986d-90b1c2c124ff", "progress": 0, "warnings": [], "daemon_id": "d9503856-47aa-437a-a435-781c5c8682f1", "session_id": "5e741620-3de9-476c-86e7-7ce656d0a5a8", "started_at": "2026-04-18T01:11:17.892141982Z", "finished_at": "2026-12-25T19:52:42.711730Z", "discovery_id": null, "daemon_version": "0.20.7", "discovery_type": {"type": "Network", "subnet_ids": null, "snmp_credentials": {"daemon_os": null, "ip_overrides": [], "default_credential": null, "default_credential_id": null}, "host_naming_fallback": "BestService"}, "last_update_at": "2026-12-25T19:52:42.405869Z", "hosts_discovered": null, "estimated_remaining_secs": null}}	{"type": "Network", "subnet_ids": null, "snmp_credentials": {"daemon_os": null, "ip_overrides": [], "default_credential": null, "default_credential_id": null}, "host_naming_fallback": "BestService"}	Network Discovery — My Site	2026-04-18 01:11:17.892141+00	2026-12-25 19:52:42.713338+00	0	f	[]
58b10ebd-c270-4a97-96f7-fee280ce16d3	b96af724-0f9c-4409-986d-90b1c2c124ff	d9503856-47aa-437a-a435-781c5c8682f1	{"type": "Historical", "results": {"error": "The daemon was idle while the server had it running this scan, and never reported how the scan ended", "phase": "Failed", "reason": "DaemonDroppedSession", "site_id": "b96af724-0f9c-4409-986d-90b1c2c124ff", "progress": 0, "warnings": [], "daemon_id": "d9503856-47aa-437a-a435-781c5c8682f1", "session_id": "032af69a-4335-4c54-ac9c-8941c44050a3", "started_at": "2026-04-18T01:11:11.692405958Z", "finished_at": "2026-12-25T19:52:42.718452Z", "discovery_id": null, "daemon_version": "0.20.7", "discovery_type": {"type": "Unified", "host_id": "39d3169e-1a02-41e6-b3c6-db9716ae6ad4", "subnet_ids": null, "scan_settings": {"arp_retries": null, "arp_rate_pps": null, "is_full_scan": false, "scan_rate_pps": null, "use_npcap_arp": false, "arp_scan_cutoff": null, "full_scan_interval": null, "port_scan_batch_size": null, "max_discovery_duration": null, "probe_raw_socket_ports": false, "trust_port_only_detections": false}, "host_naming_fallback": "BestService"}, "last_update_at": "2026-12-25T19:52:42.311217Z", "hosts_discovered": null, "estimated_remaining_secs": null}}	{"type": "Unified", "host_id": "39d3169e-1a02-41e6-b3c6-db9716ae6ad4", "subnet_ids": null, "scan_settings": {"arp_retries": null, "arp_rate_pps": null, "is_full_scan": false, "scan_rate_pps": null, "use_npcap_arp": false, "arp_scan_cutoff": null, "full_scan_interval": null, "port_scan_batch_size": null, "max_discovery_duration": null, "probe_raw_socket_ports": false, "trust_port_only_detections": false}, "host_naming_fallback": "BestService"}	Discovery	2026-04-18 01:11:11.692405+00	2026-12-25 19:52:42.719381+00	0	f	[]
f140ad45-13bb-4ca4-9ad0-4b481f29dbf3	b96af724-0f9c-4409-986d-90b1c2c124ff	d9503856-47aa-437a-a435-781c5c8682f1	{"type": "Historical", "results": {"error": "The daemon was idle while the server had it running this scan, and never reported how the scan ended", "phase": "Failed", "reason": "DaemonDroppedSession", "site_id": "b96af724-0f9c-4409-986d-90b1c2c124ff", "progress": 0, "warnings": [], "daemon_id": "d9503856-47aa-437a-a435-781c5c8682f1", "session_id": "0ffe5496-d64e-41a0-ab86-ff28eed28819", "started_at": "2026-04-18T01:11:14.286588432Z", "finished_at": "2026-12-25T19:52:42.736743Z", "discovery_id": null, "daemon_version": "0.20.7", "discovery_type": {"type": "Network", "subnet_ids": null, "snmp_credentials": {"daemon_os": null, "ip_overrides": [], "default_credential": null, "default_credential_id": null}, "host_naming_fallback": "BestService"}, "last_update_at": "2026-12-25T19:52:42.351509Z", "hosts_discovered": null, "estimated_remaining_secs": null}}	{"type": "Network", "subnet_ids": null, "snmp_credentials": {"daemon_os": null, "ip_overrides": [], "default_credential": null, "default_credential_id": null}, "host_naming_fallback": "BestService"}	Network Discovery — My Site	2026-04-18 01:11:14.286588+00	2026-12-25 19:52:42.738484+00	0	f	[]
73129b0f-9064-41c0-8b47-cf2cc5ca321e	b96af724-0f9c-4409-986d-90b1c2c124ff	d9503856-47aa-437a-a435-781c5c8682f1	{"type": "Historical", "results": {"error": "The daemon was idle while the server had it running this scan, and never reported how the scan ended", "phase": "Failed", "reason": "DaemonDroppedSession", "site_id": "b96af724-0f9c-4409-986d-90b1c2c124ff", "progress": 0, "warnings": [], "daemon_id": "d9503856-47aa-437a-a435-781c5c8682f1", "session_id": "2abdbee0-ac03-472c-b137-4321f33f03ca", "started_at": "2026-04-18T01:11:17.727006742Z", "finished_at": "2026-12-25T19:52:42.724590Z", "discovery_id": null, "daemon_version": "0.20.7", "discovery_type": {"type": "Unified", "host_id": "d4cf5d4f-39ce-4bc8-9692-0398c5897364", "subnet_ids": null, "scan_settings": {"arp_retries": null, "arp_rate_pps": null, "is_full_scan": false, "scan_rate_pps": null, "use_npcap_arp": false, "arp_scan_cutoff": null, "full_scan_interval": null, "port_scan_batch_size": null, "max_discovery_duration": null, "probe_raw_socket_ports": false, "trust_port_only_detections": false}, "host_naming_fallback": "BestService"}, "last_update_at": "2026-12-25T19:52:42.401377Z", "hosts_discovered": null, "estimated_remaining_secs": null}}	{"type": "Unified", "host_id": "d4cf5d4f-39ce-4bc8-9692-0398c5897364", "subnet_ids": null, "scan_settings": {"arp_retries": null, "arp_rate_pps": null, "is_full_scan": false, "scan_rate_pps": null, "use_npcap_arp": false, "arp_scan_cutoff": null, "full_scan_interval": null, "port_scan_batch_size": null, "max_discovery_duration": null, "probe_raw_socket_ports": false, "trust_port_only_detections": false}, "host_naming_fallback": "BestService"}	Discovery	2026-04-18 01:11:17.727006+00	2026-12-25 19:52:42.725511+00	0	f	[]
f10610a1-fceb-4e6c-83e2-ea5bac6e1ad0	b96af724-0f9c-4409-986d-90b1c2c124ff	d9503856-47aa-437a-a435-781c5c8682f1	{"type": "Historical", "results": {"error": "The daemon was idle while the server had it running this scan, and never reported how the scan ended", "phase": "Failed", "reason": "DaemonDroppedSession", "site_id": "b96af724-0f9c-4409-986d-90b1c2c124ff", "progress": 0, "warnings": [], "daemon_id": "d9503856-47aa-437a-a435-781c5c8682f1", "session_id": "22ea697f-065c-4d2e-a81f-0809764aad01", "started_at": "2026-04-18T01:11:15.640169759Z", "finished_at": "2026-12-25T19:52:42.729901Z", "discovery_id": null, "daemon_version": "0.20.7", "discovery_type": {"type": "Network", "subnet_ids": null, "snmp_credentials": {"daemon_os": null, "ip_overrides": [], "default_credential": null, "default_credential_id": null}, "host_naming_fallback": "BestService"}, "last_update_at": "2026-12-25T19:52:42.369676Z", "hosts_discovered": null, "estimated_remaining_secs": null}}	{"type": "Network", "subnet_ids": null, "snmp_credentials": {"daemon_os": null, "ip_overrides": [], "default_credential": null, "default_credential_id": null}, "host_naming_fallback": "BestService"}	Network Discovery — My Site	2026-04-18 01:11:15.640169+00	2026-12-25 19:52:42.731429+00	0	f	[]
d1c57acc-da91-43cc-83e8-76af84a7cd5b	b96af724-0f9c-4409-986d-90b1c2c124ff	d9503856-47aa-437a-a435-781c5c8682f1	{"type": "Historical", "results": {"error": "The daemon was idle while the server had it running this scan, and never reported how the scan ended", "phase": "Failed", "reason": "DaemonDroppedSession", "site_id": "b96af724-0f9c-4409-986d-90b1c2c124ff", "progress": 0, "warnings": [], "daemon_id": "d9503856-47aa-437a-a435-781c5c8682f1", "session_id": "8625c9a3-252c-4570-9b6a-e4459dde2e43", "started_at": "2026-10-05T14:18:58.075801174Z", "finished_at": "2026-12-25T19:52:45.605845Z", "discovery_id": null, "daemon_version": "0.17.2", "discovery_type": {"type": "Unified", "host_id": "38b72a6c-0aea-4147-b599-5af096f07623", "subnet_ids": null, "scan_settings": {"arp_retries": null, "arp_rate_pps": null, "is_full_scan": false, "scan_rate_pps": null, "use_npcap_arp": false, "arp_scan_cutoff": null, "full_scan_interval": null, "port_scan_batch_size": null, "max_discovery_duration": null, "probe_raw_socket_ports": false, "trust_port_only_detections": false}, "host_naming_fallback": "BestService"}, "last_update_at": "2026-12-25T19:52:45.266711Z", "hosts_discovered": null, "estimated_remaining_secs": null}}	{"type": "Unified", "host_id": "38b72a6c-0aea-4147-b599-5af096f07623", "subnet_ids": null, "scan_settings": {"arp_retries": null, "arp_rate_pps": null, "is_full_scan": false, "scan_rate_pps": null, "use_npcap_arp": false, "arp_scan_cutoff": null, "full_scan_interval": null, "port_scan_batch_size": null, "max_discovery_duration": null, "probe_raw_socket_ports": false, "trust_port_only_detections": false}, "host_naming_fallback": "BestService"}	Discovery	2026-10-05 14:18:58.075801+00	2026-12-25 19:52:45.606799+00	0	f	[]
5c751fb9-3ee4-4c63-98fd-8c6a8cc9f492	b96af724-0f9c-4409-986d-90b1c2c124ff	d9503856-47aa-437a-a435-781c5c8682f1	{"type": "Historical", "results": {"error": "The daemon was idle while the server had it running this scan, and never reported how the scan ended", "phase": "Failed", "reason": "DaemonDroppedSession", "site_id": "b96af724-0f9c-4409-986d-90b1c2c124ff", "progress": 0, "warnings": [], "daemon_id": "d9503856-47aa-437a-a435-781c5c8682f1", "session_id": "e5274c5c-4478-40d5-86c6-aabbe025f093", "started_at": "2026-02-02T19:01:57.807520644Z", "finished_at": "2026-12-25T19:52:46.089755Z", "discovery_id": null, "daemon_version": "0.17.1", "discovery_type": {"type": "SelfReport", "host_id": "37e5888d-4a4e-4ca3-908c-a8939cc75bdd"}, "last_update_at": "2026-12-25T19:52:45.670385Z", "hosts_discovered": null, "estimated_remaining_secs": null}}	{"type": "SelfReport", "host_id": "37e5888d-4a4e-4ca3-908c-a8939cc75bdd"}	Self Report — My Site	2026-02-02 19:01:57.80752+00	2026-12-25 19:52:46.091423+00	0	f	[]
ddb1a893-ba21-466d-b026-6008cd1f4008	b96af724-0f9c-4409-986d-90b1c2c124ff	d9503856-47aa-437a-a435-781c5c8682f1	{"type": "Historical", "results": {"error": "The daemon was idle while the server had it running this scan, and never reported how the scan ended", "phase": "Failed", "reason": "DaemonDroppedSession", "site_id": "b96af724-0f9c-4409-986d-90b1c2c124ff", "progress": 0, "warnings": [], "daemon_id": "d9503856-47aa-437a-a435-781c5c8682f1", "session_id": "d36fca8d-dbbc-4cad-a19f-f495eacf6234", "started_at": "2026-02-28T21:19:27.224801293Z", "finished_at": "2026-12-25T19:52:49.397538Z", "discovery_id": null, "daemon_version": "0.14.3", "discovery_type": {"type": "Network", "subnet_ids": null, "snmp_credentials": {"daemon_os": null, "ip_overrides": [], "default_credential": null, "default_credential_id": null}, "host_naming_fallback": "BestService"}, "last_update_at": "2026-12-25T19:52:48.716912Z", "hosts_discovered": null, "estimated_remaining_secs": null}}	{"type": "Network", "subnet_ids": null, "snmp_credentials": {"daemon_os": null, "ip_overrides": [], "default_credential": null, "default_credential_id": null}, "host_naming_fallback": "BestService"}	Network Discovery — My Site	2026-02-28 21:19:27.224801+00	2026-12-25 19:52:49.399107+00	0	f	[]
b28cf291-8313-4db5-ad13-2c0510c7d911	b96af724-0f9c-4409-986d-90b1c2c124ff	d9503856-47aa-437a-a435-781c5c8682f1	{"type": "Historical", "results": {"error": "The daemon was idle while the server had it running this scan, and never reported how the scan ended", "phase": "Failed", "reason": "DaemonDroppedSession", "site_id": "b96af724-0f9c-4409-986d-90b1c2c124ff", "progress": 0, "warnings": [], "daemon_id": "d9503856-47aa-437a-a435-781c5c8682f1", "session_id": "b39cff2d-d385-4ab8-8097-66c2190dae09", "started_at": "2026-03-06T23:20:38.018012792Z", "finished_at": "2026-12-25T19:52:55.818486Z", "discovery_id": null, "daemon_version": "0.17.12", "discovery_type": {"type": "SelfReport", "host_id": "6fd7ccd6-6ea7-4880-b5e5-ad545df36544"}, "last_update_at": "2026-12-25T19:52:55.102305Z", "hosts_discovered": null, "estimated_remaining_secs": null}}	{"type": "SelfReport", "host_id": "6fd7ccd6-6ea7-4880-b5e5-ad545df36544"}	Self Report — My Site	2026-03-06 23:20:38.018012+00	2026-12-25 19:52:55.820226+00	0	f	[]
6fea8bc1-77cf-48a2-ab78-a42e85474be8	b96af724-0f9c-4409-986d-90b1c2c124ff	d9503856-47aa-437a-a435-781c5c8682f1	{"type": "Historical", "results": {"error": "The daemon was idle while the server had it running this scan, and never reported how the scan ended", "phase": "Failed", "reason": "DaemonDroppedSession", "site_id": "b96af724-0f9c-4409-986d-90b1c2c124ff", "progress": 0, "warnings": [], "daemon_id": "d9503856-47aa-437a-a435-781c5c8682f1", "session_id": "34c804c2-c01c-4104-a3b3-e31ae6dd0b6f", "started_at": "2026-04-18T01:11:17.355650194Z", "finished_at": "2026-12-25T19:52:42.743813Z", "discovery_id": null, "daemon_version": "0.20.7", "discovery_type": {"type": "Network", "subnet_ids": null, "snmp_credentials": {"daemon_os": null, "ip_overrides": [], "default_credential": null, "default_credential_id": null}, "host_naming_fallback": "BestService"}, "last_update_at": "2026-12-25T19:52:42.396761Z", "hosts_discovered": null, "estimated_remaining_secs": null}}	{"type": "Network", "subnet_ids": null, "snmp_credentials": {"daemon_os": null, "ip_overrides": [], "default_credential": null, "default_credential_id": null}, "host_naming_fallback": "BestService"}	Network Discovery — My Site	2026-04-18 01:11:17.35565+00	2026-12-25 19:52:42.745466+00	0	f	[]
6f0075ab-d94b-4a79-9451-163a0d2699a0	b96af724-0f9c-4409-986d-90b1c2c124ff	d9503856-47aa-437a-a435-781c5c8682f1	{"type": "Historical", "results": {"error": "The daemon was idle while the server had it running this scan, and never reported how the scan ended", "phase": "Failed", "reason": "DaemonDroppedSession", "site_id": "b96af724-0f9c-4409-986d-90b1c2c124ff", "progress": 0, "warnings": [], "daemon_id": "d9503856-47aa-437a-a435-781c5c8682f1", "session_id": "5bd5e93e-a606-4c6e-b159-b04879bdd801", "started_at": "2026-04-18T01:11:12.972982217Z", "finished_at": "2026-12-25T19:52:42.749958Z", "discovery_id": null, "daemon_version": "0.20.7", "discovery_type": {"type": "Network", "subnet_ids": null, "snmp_credentials": {"daemon_os": null, "ip_overrides": [], "default_credential": null, "default_credential_id": null}, "host_naming_fallback": "BestService"}, "last_update_at": "2026-12-25T19:52:42.333688Z", "hosts_discovered": null, "estimated_remaining_secs": null}}	{"type": "Network", "subnet_ids": null, "snmp_credentials": {"daemon_os": null, "ip_overrides": [], "default_credential": null, "default_credential_id": null}, "host_naming_fallback": "BestService"}	Network Discovery — My Site	2026-04-18 01:11:12.972982+00	2026-12-25 19:52:42.751685+00	0	f	[]
82de2551-6086-4af5-abb4-e30b68296cb4	b96af724-0f9c-4409-986d-90b1c2c124ff	d9503856-47aa-437a-a435-781c5c8682f1	{"type": "Historical", "results": {"error": "The daemon was idle while the server had it running this scan, and never reported how the scan ended", "phase": "Failed", "reason": "DaemonDroppedSession", "site_id": "b96af724-0f9c-4409-986d-90b1c2c124ff", "progress": 0, "warnings": [], "daemon_id": "d9503856-47aa-437a-a435-781c5c8682f1", "session_id": "ec9dc330-67d0-4ce5-94d8-506859c74940", "started_at": "2026-04-18T01:11:15.092803666Z", "finished_at": "2026-12-25T19:52:42.755941Z", "discovery_id": null, "daemon_version": "0.20.7", "discovery_type": {"type": "Network", "subnet_ids": null, "snmp_credentials": {"daemon_os": null, "ip_overrides": [], "default_credential": null, "default_credential_id": null}, "host_naming_fallback": "BestService"}, "last_update_at": "2026-12-25T19:52:42.360477Z", "hosts_discovered": null, "estimated_remaining_secs": null}}	{"type": "Network", "subnet_ids": null, "snmp_credentials": {"daemon_os": null, "ip_overrides": [], "default_credential": null, "default_credential_id": null}, "host_naming_fallback": "BestService"}	Network Discovery — My Site	2026-04-18 01:11:15.092803+00	2026-12-25 19:52:42.757534+00	0	f	[]
a164120e-acd6-42af-8805-5b30fedeaa17	b96af724-0f9c-4409-986d-90b1c2c124ff	d9503856-47aa-437a-a435-781c5c8682f1	{"type": "Historical", "results": {"error": "The daemon was idle while the server had it running this scan, and never reported how the scan ended", "phase": "Failed", "reason": "DaemonDroppedSession", "site_id": "b96af724-0f9c-4409-986d-90b1c2c124ff", "progress": 0, "warnings": [], "daemon_id": "d9503856-47aa-437a-a435-781c5c8682f1", "session_id": "f5a833cc-002f-41e1-b540-c0a623d6775c", "started_at": "2026-01-25T23:12:10.196614920Z", "finished_at": "2026-12-25T19:52:43.779887Z", "discovery_id": null, "daemon_version": "0.15.2", "discovery_type": {"type": "SelfReport", "host_id": "7c51d243-60ef-4994-b7db-fa41b23b3644"}, "last_update_at": "2026-12-25T19:52:43.161183Z", "hosts_discovered": null, "estimated_remaining_secs": null}}	{"type": "SelfReport", "host_id": "7c51d243-60ef-4994-b7db-fa41b23b3644"}	Self Report — My Site	2026-01-25 23:12:10.196614+00	2026-12-25 19:52:43.781576+00	0	f	[]
5f345695-6bfa-4fe0-ada3-8e06f4631562	b96af724-0f9c-4409-986d-90b1c2c124ff	d9503856-47aa-437a-a435-781c5c8682f1	{"type": "Historical", "results": {"error": "The daemon was idle while the server had it running this scan, and never reported how the scan ended", "phase": "Failed", "reason": "DaemonDroppedSession", "site_id": "b96af724-0f9c-4409-986d-90b1c2c124ff", "progress": 0, "warnings": [], "daemon_id": "d9503856-47aa-437a-a435-781c5c8682f1", "session_id": "37559eea-aa20-4b8c-ba39-ee899c2fc556", "started_at": "2026-01-05T04:59:56.694889798Z", "finished_at": "2026-12-25T19:52:44.557274Z", "discovery_id": null, "daemon_version": "0.20.5", "discovery_type": {"type": "Network", "subnet_ids": null, "snmp_credentials": {"daemon_os": null, "ip_overrides": [], "default_credential": null, "default_credential_id": null}, "host_naming_fallback": "BestService"}, "last_update_at": "2026-12-25T19:52:44.287290Z", "hosts_discovered": null, "estimated_remaining_secs": null}}	{"type": "Network", "subnet_ids": null, "snmp_credentials": {"daemon_os": null, "ip_overrides": [], "default_credential": null, "default_credential_id": null}, "host_naming_fallback": "BestService"}	Network Discovery — My Site	2026-01-05 04:59:56.694889+00	2026-12-25 19:52:44.559051+00	0	f	[]
87485bbc-f6ae-445f-af75-758b9ef278cd	b96af724-0f9c-4409-986d-90b1c2c124ff	d9503856-47aa-437a-a435-781c5c8682f1	{"type": "Historical", "results": {"error": "The daemon was idle while the server had it running this scan, and never reported how the scan ended", "phase": "Failed", "reason": "DaemonDroppedSession", "site_id": "b96af724-0f9c-4409-986d-90b1c2c124ff", "progress": 0, "warnings": [], "daemon_id": "d9503856-47aa-437a-a435-781c5c8682f1", "session_id": "5b2fda95-677f-4f93-a93f-daca41bf3af3", "started_at": "2026-07-01T17:45:06.329649066Z", "finished_at": "2026-12-25T19:52:46.098144Z", "discovery_id": null, "daemon_version": "0.17.1", "discovery_type": {"type": "Unified", "host_id": "e56072d7-8284-4090-9a48-d04892a27b80", "subnet_ids": null, "scan_settings": {"arp_retries": null, "arp_rate_pps": null, "is_full_scan": false, "scan_rate_pps": null, "use_npcap_arp": false, "arp_scan_cutoff": null, "full_scan_interval": null, "port_scan_batch_size": null, "max_discovery_duration": null, "probe_raw_socket_ports": false, "trust_port_only_detections": false}, "host_naming_fallback": "BestService"}, "last_update_at": "2026-12-25T19:52:45.627765Z", "hosts_discovered": null, "estimated_remaining_secs": null}}	{"type": "Unified", "host_id": "e56072d7-8284-4090-9a48-d04892a27b80", "subnet_ids": null, "scan_settings": {"arp_retries": null, "arp_rate_pps": null, "is_full_scan": false, "scan_rate_pps": null, "use_npcap_arp": false, "arp_scan_cutoff": null, "full_scan_interval": null, "port_scan_batch_size": null, "max_discovery_duration": null, "probe_raw_socket_ports": false, "trust_port_only_detections": false}, "host_naming_fallback": "BestService"}	Discovery	2026-07-01 17:45:06.329649+00	2026-12-25 19:52:46.099099+00	0	f	[]
0805d347-0468-47a3-82cf-080ab2a636a5	b96af724-0f9c-4409-986d-90b1c2c124ff	d9503856-47aa-437a-a435-781c5c8682f1	{"type": "Historical", "results": {"error": "The daemon was idle while the server had it running this scan, and never reported how the scan ended", "phase": "Failed", "reason": "DaemonDroppedSession", "site_id": "b96af724-0f9c-4409-986d-90b1c2c124ff", "progress": 0, "warnings": [], "daemon_id": "d9503856-47aa-437a-a435-781c5c8682f1", "session_id": "dffcf028-aec7-4cf0-b653-a75256967eeb", "started_at": "2026-12-03T21:21:18.868651Z", "finished_at": "2026-12-25T19:52:43.776571Z", "discovery_id": null, "daemon_version": "0.15.2", "discovery_type": {"type": "Unified", "host_id": "c7bbf5a6-7fd1-4e96-9875-1eebafebaa7e", "subnet_ids": null, "scan_settings": {"arp_retries": null, "arp_rate_pps": null, "is_full_scan": false, "scan_rate_pps": null, "use_npcap_arp": false, "arp_scan_cutoff": null, "full_scan_interval": null, "port_scan_batch_size": null, "max_discovery_duration": null, "probe_raw_socket_ports": false, "trust_port_only_detections": false}, "host_naming_fallback": "BestService"}, "last_update_at": "2026-12-25T19:52:43.443194Z", "hosts_discovered": null, "last_activity_at": "2026-12-03T21:21:18.868Z", "estimated_remaining_secs": null}}	{"type": "Unified", "host_id": "c7bbf5a6-7fd1-4e96-9875-1eebafebaa7e", "subnet_ids": null, "scan_settings": {"arp_retries": null, "arp_rate_pps": null, "is_full_scan": false, "scan_rate_pps": null, "use_npcap_arp": false, "arp_scan_cutoff": null, "full_scan_interval": null, "port_scan_batch_size": null, "max_discovery_duration": null, "probe_raw_socket_ports": false, "trust_port_only_detections": false}, "host_naming_fallback": "BestService"}	Discovery	2026-12-03 21:21:18.868651+00	2026-12-25 19:52:43.777625+00	0	f	[]
205e4385-638c-402f-a23c-d939ab5bbfc3	b96af724-0f9c-4409-986d-90b1c2c124ff	d9503856-47aa-437a-a435-781c5c8682f1	{"type": "Historical", "results": {"error": "The daemon was idle while the server had it running this scan, and never reported how the scan ended", "phase": "Failed", "reason": "DaemonDroppedSession", "site_id": "b96af724-0f9c-4409-986d-90b1c2c124ff", "progress": 0, "warnings": [], "daemon_id": "d9503856-47aa-437a-a435-781c5c8682f1", "session_id": "06f71522-f4a4-4d87-9785-a442e797d994", "started_at": "2026-06-28T16:02:26.238749468Z", "finished_at": "2026-12-25T19:52:46.578688Z", "discovery_id": null, "daemon_version": "0.20.3", "discovery_type": {"type": "Unified", "host_id": "793047bd-2b38-4e62-8dd9-36ab1aa73797", "subnet_ids": null, "scan_settings": {"arp_retries": null, "arp_rate_pps": null, "is_full_scan": false, "scan_rate_pps": null, "use_npcap_arp": false, "arp_scan_cutoff": null, "full_scan_interval": null, "port_scan_batch_size": null, "max_discovery_duration": null, "probe_raw_socket_ports": false, "trust_port_only_detections": false}, "host_naming_fallback": "BestService"}, "last_update_at": "2026-12-25T19:52:46.118971Z", "hosts_discovered": null, "estimated_remaining_secs": null}}	{"type": "Unified", "host_id": "793047bd-2b38-4e62-8dd9-36ab1aa73797", "subnet_ids": null, "scan_settings": {"arp_retries": null, "arp_rate_pps": null, "is_full_scan": false, "scan_rate_pps": null, "use_npcap_arp": false, "arp_scan_cutoff": null, "full_scan_interval": null, "port_scan_batch_size": null, "max_discovery_duration": null, "probe_raw_socket_ports": false, "trust_port_only_detections": false}, "host_naming_fallback": "BestService"}	Discovery	2026-06-28 16:02:26.238749+00	2026-12-25 19:52:46.579619+00	0	f	[]
69c17e1d-2547-40e0-9764-1326570d44c8	b96af724-0f9c-4409-986d-90b1c2c124ff	d9503856-47aa-437a-a435-781c5c8682f1	{"type": "Historical", "results": {"error": "The daemon was idle while the server had it running this scan, and never reported how the scan ended", "phase": "Failed", "reason": "DaemonDroppedSession", "site_id": "b96af724-0f9c-4409-986d-90b1c2c124ff", "progress": 0, "warnings": [], "daemon_id": "d9503856-47aa-437a-a435-781c5c8682f1", "session_id": "927175d4-7258-4b40-a656-8412141305c5", "started_at": "2026-02-04T01:53:52.212090885Z", "finished_at": "2026-12-25T19:52:50.475604Z", "discovery_id": null, "daemon_version": "0.17.0", "discovery_type": {"type": "SelfReport", "host_id": "e0313f98-eeac-4055-beb3-7012a7bd7510"}, "last_update_at": "2026-12-25T19:52:49.443816Z", "hosts_discovered": null, "estimated_remaining_secs": null}}	{"type": "SelfReport", "host_id": "e0313f98-eeac-4055-beb3-7012a7bd7510"}	Self Report — My Site	2026-02-04 01:53:52.21209+00	2026-12-25 19:52:50.47753+00	0	f	[]
73173140-4247-45d5-a36c-411d1de0a081	b96af724-0f9c-4409-986d-90b1c2c124ff	d9503856-47aa-437a-a435-781c5c8682f1	{"type": "Historical", "results": {"error": "The daemon was idle while the server had it running this scan, and never reported how the scan ended", "phase": "Failed", "reason": "DaemonDroppedSession", "site_id": "b96af724-0f9c-4409-986d-90b1c2c124ff", "progress": 0, "warnings": [], "daemon_id": "d9503856-47aa-437a-a435-781c5c8682f1", "session_id": "6a03df7f-6023-4f74-893b-f9bb39cb8d98", "started_at": "2026-10-29T03:47:06.824079209Z", "finished_at": "2026-12-25T19:52:51.318478Z", "discovery_id": null, "daemon_version": "0.15.5", "discovery_type": {"type": "Unified", "host_id": "f591b8f3-e44c-4fab-bb81-9b67c29df370", "subnet_ids": null, "scan_settings": {"arp_retries": null, "arp_rate_pps": null, "is_full_scan": false, "scan_rate_pps": null, "use_npcap_arp": false, "arp_scan_cutoff": null, "full_scan_interval": null, "port_scan_batch_size": null, "max_discovery_duration": null, "probe_raw_socket_ports": false, "trust_port_only_detections": false}, "host_naming_fallback": "BestService"}, "last_update_at": "2026-12-25T19:52:50.989213Z", "hosts_discovered": null, "estimated_remaining_secs": null}}	{"type": "Unified", "host_id": "f591b8f3-e44c-4fab-bb81-9b67c29df370", "subnet_ids": null, "scan_settings": {"arp_retries": null, "arp_rate_pps": null, "is_full_scan": false, "scan_rate_pps": null, "use_npcap_arp": false, "arp_scan_cutoff": null, "full_scan_interval": null, "port_scan_batch_size": null, "max_discovery_duration": null, "probe_raw_socket_ports": false, "trust_port_only_detections": false}, "host_naming_fallback": "BestService"}	Discovery	2026-10-29 03:47:06.824079+00	2026-12-25 19:52:51.319618+00	0	f	[]
5759d73d-5780-4ab5-a069-a04a8b962c8c	b96af724-0f9c-4409-986d-90b1c2c124ff	d9503856-47aa-437a-a435-781c5c8682f1	{"type": "Historical", "results": {"error": "The daemon was idle while the server had it running this scan, and never reported how the scan ended", "phase": "Failed", "reason": "DaemonDroppedSession", "site_id": "b96af724-0f9c-4409-986d-90b1c2c124ff", "progress": 0, "warnings": [], "daemon_id": "d9503856-47aa-437a-a435-781c5c8682f1", "session_id": "e903943a-3b77-43c1-a9ad-824cb543557b", "started_at": "2026-10-07T13:09:38.731246701Z", "finished_at": "2026-12-25T19:53:00.351631Z", "discovery_id": null, "daemon_version": "0.18.0", "discovery_type": {"type": "Unified", "host_id": "bd485d9c-d591-4aae-a253-1eca3ff34bbb", "subnet_ids": null, "scan_settings": {"arp_retries": null, "arp_rate_pps": null, "is_full_scan": false, "scan_rate_pps": null, "use_npcap_arp": false, "arp_scan_cutoff": null, "full_scan_interval": null, "port_scan_batch_size": null, "max_discovery_duration": null, "probe_raw_socket_ports": false, "trust_port_only_detections": false}, "host_naming_fallback": "BestService"}, "last_update_at": "2026-12-25T19:53:00.068256Z", "hosts_discovered": null, "estimated_remaining_secs": null}}	{"type": "Unified", "host_id": "bd485d9c-d591-4aae-a253-1eca3ff34bbb", "subnet_ids": null, "scan_settings": {"arp_retries": null, "arp_rate_pps": null, "is_full_scan": false, "scan_rate_pps": null, "use_npcap_arp": false, "arp_scan_cutoff": null, "full_scan_interval": null, "port_scan_batch_size": null, "max_discovery_duration": null, "probe_raw_socket_ports": false, "trust_port_only_detections": false}, "host_naming_fallback": "BestService"}	Discovery	2026-10-07 13:09:38.731246+00	2026-12-25 19:53:00.352693+00	0	f	[]
8aa55ab7-0979-4b16-a3b1-f94c77820331	b96af724-0f9c-4409-986d-90b1c2c124ff	d9503856-47aa-437a-a435-781c5c8682f1	{"type": "Historical", "results": {"error": "The daemon was idle while the server had it running this scan, and never reported how the scan ended", "phase": "Failed", "reason": "DaemonDroppedSession", "site_id": "b96af724-0f9c-4409-986d-90b1c2c124ff", "progress": 0, "warnings": [], "daemon_id": "d9503856-47aa-437a-a435-781c5c8682f1", "session_id": "580379b9-0101-428f-baef-843afbc5dfee", "started_at": "2026-01-26T14:03:54.326189222Z", "finished_at": "2026-12-25T19:52:43.782524Z", "discovery_id": null, "daemon_version": "0.15.2", "discovery_type": {"type": "Network", "subnet_ids": null, "snmp_credentials": {"daemon_os": null, "ip_overrides": [], "default_credential": null, "default_credential_id": null}, "host_naming_fallback": "BestService"}, "last_update_at": "2026-12-25T19:52:43.156625Z", "hosts_discovered": null, "estimated_remaining_secs": null}}	{"type": "Network", "subnet_ids": null, "snmp_credentials": {"daemon_os": null, "ip_overrides": [], "default_credential": null, "default_credential_id": null}, "host_naming_fallback": "BestService"}	Network Discovery — My Site	2026-01-26 14:03:54.326189+00	2026-12-25 19:52:43.784241+00	0	f	[]
563a9ffb-4ce6-49ff-937d-44582a163351	b96af724-0f9c-4409-986d-90b1c2c124ff	d9503856-47aa-437a-a435-781c5c8682f1	{"type": "Historical", "results": {"error": "The daemon was idle while the server had it running this scan, and never reported how the scan ended", "phase": "Failed", "reason": "DaemonDroppedSession", "site_id": "b96af724-0f9c-4409-986d-90b1c2c124ff", "progress": 0, "warnings": [], "daemon_id": "d9503856-47aa-437a-a435-781c5c8682f1", "session_id": "ae3a3d90-03a9-4961-a1d4-840e661d29a8", "started_at": "2026-02-11T02:46:52.998653452Z", "finished_at": "2026-12-25T19:52:49.388061Z", "discovery_id": null, "daemon_version": "0.14.3", "discovery_type": {"type": "Network", "subnet_ids": null, "snmp_credentials": {"daemon_os": null, "ip_overrides": [], "default_credential": null, "default_credential_id": null}, "host_naming_fallback": "BestService"}, "last_update_at": "2026-12-25T19:52:48.005909Z", "hosts_discovered": null, "estimated_remaining_secs": null}}	{"type": "Network", "subnet_ids": null, "snmp_credentials": {"daemon_os": null, "ip_overrides": [], "default_credential": null, "default_credential_id": null}, "host_naming_fallback": "BestService"}	Network Discovery — My Site	2026-02-11 02:46:52.998653+00	2026-12-25 19:52:49.3899+00	0	f	[]
78da800a-f214-4559-8df5-18ed0fa80f21	b96af724-0f9c-4409-986d-90b1c2c124ff	d9503856-47aa-437a-a435-781c5c8682f1	{"type": "Historical", "results": {"error": "The daemon was idle while the server had it running this scan, and never reported how the scan ended", "phase": "Failed", "reason": "DaemonDroppedSession", "site_id": "b96af724-0f9c-4409-986d-90b1c2c124ff", "progress": 0, "warnings": [], "daemon_id": "d9503856-47aa-437a-a435-781c5c8682f1", "session_id": "ff3dfff8-b772-4147-bc5c-c2806e8e84a4", "started_at": "2026-02-28T03:11:21.545902350Z", "finished_at": "2026-12-25T19:52:49.405762Z", "discovery_id": null, "daemon_version": "0.14.3", "discovery_type": {"type": "Network", "subnet_ids": null, "snmp_credentials": {"daemon_os": null, "ip_overrides": [], "default_credential": null, "default_credential_id": null}, "host_naming_fallback": "BestService"}, "last_update_at": "2026-12-25T19:52:47.316991Z", "hosts_discovered": null, "estimated_remaining_secs": null}}	{"type": "Network", "subnet_ids": null, "snmp_credentials": {"daemon_os": null, "ip_overrides": [], "default_credential": null, "default_credential_id": null}, "host_naming_fallback": "BestService"}	Network Discovery — My Site	2026-02-28 03:11:21.545902+00	2026-12-25 19:52:49.407323+00	0	f	[]
4f2db2a8-4012-4386-ae57-dd4d7a587459	b96af724-0f9c-4409-986d-90b1c2c124ff	d9503856-47aa-437a-a435-781c5c8682f1	{"type": "Historical", "results": {"error": "The daemon was idle while the server had it running this scan, and never reported how the scan ended", "phase": "Failed", "reason": "DaemonDroppedSession", "site_id": "b96af724-0f9c-4409-986d-90b1c2c124ff", "progress": 0, "warnings": [], "daemon_id": "d9503856-47aa-437a-a435-781c5c8682f1", "session_id": "7c9364ea-b95f-4e96-b958-a71e1e3826df", "started_at": "2026-08-26T01:54:31.081144679Z", "finished_at": "2026-12-25T19:52:50.488229Z", "discovery_id": null, "daemon_version": "0.17.0", "discovery_type": {"type": "Unified", "host_id": "6a1dd7f3-9b36-49b1-b554-1ef783b14e5d", "subnet_ids": null, "scan_settings": {"arp_retries": null, "arp_rate_pps": null, "is_full_scan": false, "scan_rate_pps": null, "use_npcap_arp": false, "arp_scan_cutoff": null, "full_scan_interval": null, "port_scan_batch_size": null, "max_discovery_duration": null, "probe_raw_socket_ports": false, "trust_port_only_detections": false}, "host_naming_fallback": "BestService"}, "last_update_at": "2026-12-25T19:52:49.801599Z", "hosts_discovered": null, "estimated_remaining_secs": null}}	{"type": "Unified", "host_id": "6a1dd7f3-9b36-49b1-b554-1ef783b14e5d", "subnet_ids": null, "scan_settings": {"arp_retries": null, "arp_rate_pps": null, "is_full_scan": false, "scan_rate_pps": null, "use_npcap_arp": false, "arp_scan_cutoff": null, "full_scan_interval": null, "port_scan_batch_size": null, "max_discovery_duration": null, "probe_raw_socket_ports": false, "trust_port_only_detections": false}, "host_naming_fallback": "BestService"}	Discovery	2026-08-26 01:54:31.081144+00	2026-12-25 19:52:50.48921+00	0	f	[]
ed4f1ee8-5225-4b42-a9f0-1e611a4ede52	b96af724-0f9c-4409-986d-90b1c2c124ff	d9503856-47aa-437a-a435-781c5c8682f1	{"type": "Historical", "results": {"error": "The daemon was idle while the server had it running this scan, and never reported how the scan ended", "phase": "Failed", "reason": "DaemonDroppedSession", "site_id": "b96af724-0f9c-4409-986d-90b1c2c124ff", "progress": 0, "warnings": [], "daemon_id": "d9503856-47aa-437a-a435-781c5c8682f1", "session_id": "4e1e43c0-b63f-41df-ba3a-71683fef4763", "started_at": "2026-02-04T01:54:22.209258404Z", "finished_at": "2026-12-25T19:52:50.494053Z", "discovery_id": null, "daemon_version": "0.17.0", "discovery_type": {"type": "Network", "subnet_ids": null, "snmp_credentials": {"daemon_os": null, "ip_overrides": [], "default_credential": null, "default_credential_id": null}, "host_naming_fallback": "BestService"}, "last_update_at": "2026-12-25T19:52:49.484841Z", "hosts_discovered": null, "estimated_remaining_secs": null}}	{"type": "Network", "subnet_ids": null, "snmp_credentials": {"daemon_os": null, "ip_overrides": [], "default_credential": null, "default_credential_id": null}, "host_naming_fallback": "BestService"}	Network Discovery — My Site	2026-02-04 01:54:22.209258+00	2026-12-25 19:52:50.49564+00	0	f	[]
7e045bd4-1158-47de-8127-1874f4782018	b96af724-0f9c-4409-986d-90b1c2c124ff	d9503856-47aa-437a-a435-781c5c8682f1	{"type": "Historical", "results": {"error": "The daemon was idle while the server had it running this scan, and never reported how the scan ended", "phase": "Failed", "reason": "DaemonDroppedSession", "site_id": "b96af724-0f9c-4409-986d-90b1c2c124ff", "progress": 0, "warnings": [], "daemon_id": "d9503856-47aa-437a-a435-781c5c8682f1", "session_id": "d53d5b11-b914-4af1-bf04-5d6e47899de1", "started_at": "2026-01-23T03:40:39.007214962Z", "finished_at": "2026-12-25T19:52:56.492097Z", "discovery_id": null, "daemon_version": "0.18.1", "discovery_type": {"type": "Network", "subnet_ids": null, "snmp_credentials": {"daemon_os": null, "ip_overrides": [], "default_credential": null, "default_credential_id": null}, "host_naming_fallback": "BestService"}, "last_update_at": "2026-12-25T19:52:56.214361Z", "hosts_discovered": null, "estimated_remaining_secs": null}}	{"type": "Network", "subnet_ids": null, "snmp_credentials": {"daemon_os": null, "ip_overrides": [], "default_credential": null, "default_credential_id": null}, "host_naming_fallback": "BestService"}	Network Discovery — My Site	2026-01-23 03:40:39.007214+00	2026-12-25 19:52:56.493781+00	0	f	[]
6f9751ec-5c66-46f3-9a31-a755957e8ac0	b96af724-0f9c-4409-986d-90b1c2c124ff	d9503856-47aa-437a-a435-781c5c8682f1	{"type": "Historical", "results": {"error": "The daemon was idle while the server had it running this scan, and never reported how the scan ended", "phase": "Failed", "reason": "DaemonDroppedSession", "site_id": "b96af724-0f9c-4409-986d-90b1c2c124ff", "progress": 0, "warnings": [], "daemon_id": "d9503856-47aa-437a-a435-781c5c8682f1", "session_id": "9478634a-d980-4211-b0fa-ac0e884de1ad", "started_at": "2026-10-05T14:23:50.058326236Z", "finished_at": "2026-12-25T19:52:45.602681Z", "discovery_id": null, "daemon_version": "0.17.2", "discovery_type": {"type": "Unified", "host_id": "a93aa532-b5e3-4e61-b44e-7701d1d5416b", "subnet_ids": null, "scan_settings": {"arp_retries": null, "arp_rate_pps": null, "is_full_scan": false, "scan_rate_pps": null, "use_npcap_arp": false, "arp_scan_cutoff": null, "full_scan_interval": null, "port_scan_batch_size": null, "max_discovery_duration": null, "probe_raw_socket_ports": false, "trust_port_only_detections": false}, "host_naming_fallback": "BestService"}, "last_update_at": "2026-12-25T19:52:45.333141Z", "hosts_discovered": null, "estimated_remaining_secs": null}}	{"type": "Unified", "host_id": "a93aa532-b5e3-4e61-b44e-7701d1d5416b", "subnet_ids": null, "scan_settings": {"arp_retries": null, "arp_rate_pps": null, "is_full_scan": false, "scan_rate_pps": null, "use_npcap_arp": false, "arp_scan_cutoff": null, "full_scan_interval": null, "port_scan_batch_size": null, "max_discovery_duration": null, "probe_raw_socket_ports": false, "trust_port_only_detections": false}, "host_naming_fallback": "BestService"}	Discovery	2026-10-05 14:23:50.058326+00	2026-12-25 19:52:45.603709+00	0	f	[]
ef7ccfea-ac8f-47a5-a5de-267c71f18b95	b96af724-0f9c-4409-986d-90b1c2c124ff	d9503856-47aa-437a-a435-781c5c8682f1	{"type": "Historical", "results": {"error": "The daemon was idle while the server had it running this scan, and never reported how the scan ended", "phase": "Failed", "reason": "DaemonDroppedSession", "site_id": "b96af724-0f9c-4409-986d-90b1c2c124ff", "progress": 0, "warnings": [], "daemon_id": "d9503856-47aa-437a-a435-781c5c8682f1", "session_id": "e39a2b83-3f31-4943-abbc-ba31d154ce16", "started_at": "2026-02-11T02:46:23.000125066Z", "finished_at": "2026-12-25T19:52:49.391988Z", "discovery_id": null, "daemon_version": "0.14.3", "discovery_type": {"type": "SelfReport", "host_id": "d4234791-d4ee-4257-a9d3-a257b5e1e3b9"}, "last_update_at": "2026-12-25T19:52:47.963161Z", "hosts_discovered": null, "estimated_remaining_secs": null}}	{"type": "SelfReport", "host_id": "d4234791-d4ee-4257-a9d3-a257b5e1e3b9"}	Self Report — My Site	2026-02-11 02:46:23.000125+00	2026-12-25 19:52:49.393652+00	0	f	[]
3d1f7141-0a82-45c7-8dd9-e32f719a9a37	b96af724-0f9c-4409-986d-90b1c2c124ff	d9503856-47aa-437a-a435-781c5c8682f1	{"type": "Historical", "results": {"error": "The daemon was idle while the server had it running this scan, and never reported how the scan ended", "phase": "Failed", "reason": "DaemonDroppedSession", "site_id": "b96af724-0f9c-4409-986d-90b1c2c124ff", "progress": 0, "warnings": [], "daemon_id": "d9503856-47aa-437a-a435-781c5c8682f1", "session_id": "1a2a6d39-262b-45ff-80c8-1f8742f766af", "started_at": "2026-02-28T03:10:51.549945495Z", "finished_at": "2026-12-25T19:52:49.409208Z", "discovery_id": null, "daemon_version": "0.14.3", "discovery_type": {"type": "SelfReport", "host_id": "422f12c5-aed6-4cdc-aab7-a281212ef855"}, "last_update_at": "2026-12-25T19:52:47.273275Z", "hosts_discovered": null, "estimated_remaining_secs": null}}	{"type": "SelfReport", "host_id": "422f12c5-aed6-4cdc-aab7-a281212ef855"}	Self Report — My Site	2026-02-28 03:10:51.549945+00	2026-12-25 19:52:49.410579+00	0	f	[]
c1672ff8-bfd2-4102-9bed-285581054a0f	b96af724-0f9c-4409-986d-90b1c2c124ff	d9503856-47aa-437a-a435-781c5c8682f1	{"type": "Historical", "results": {"error": "The daemon was idle while the server had it running this scan, and never reported how the scan ended", "phase": "Failed", "reason": "DaemonDroppedSession", "site_id": "b96af724-0f9c-4409-986d-90b1c2c124ff", "progress": 0, "warnings": [], "daemon_id": "d9503856-47aa-437a-a435-781c5c8682f1", "session_id": "c17fbe8e-8128-45b1-b2b5-afef7e2c082f", "started_at": "2026-02-23T01:47:37.649663614Z", "finished_at": "2026-12-25T19:52:49.413879Z", "discovery_id": null, "daemon_version": "0.14.3", "discovery_type": {"type": "Network", "subnet_ids": null, "snmp_credentials": {"daemon_os": null, "ip_overrides": [], "default_credential": null, "default_credential_id": null}, "host_naming_fallback": "BestService"}, "last_update_at": "2026-12-25T19:52:47.663297Z", "hosts_discovered": null, "estimated_remaining_secs": null}}	{"type": "Network", "subnet_ids": null, "snmp_credentials": {"daemon_os": null, "ip_overrides": [], "default_credential": null, "default_credential_id": null}, "host_naming_fallback": "BestService"}	Network Discovery — My Site	2026-02-23 01:47:37.649663+00	2026-12-25 19:52:49.415606+00	0	f	[]
97e7328c-d161-4da7-b00b-05f9323ba0af	b96af724-0f9c-4409-986d-90b1c2c124ff	d9503856-47aa-437a-a435-781c5c8682f1	{"type": "Historical", "results": {"error": "The daemon was idle while the server had it running this scan, and never reported how the scan ended", "phase": "Failed", "reason": "DaemonDroppedSession", "site_id": "b96af724-0f9c-4409-986d-90b1c2c124ff", "progress": 0, "warnings": [], "daemon_id": "d9503856-47aa-437a-a435-781c5c8682f1", "session_id": "13af9d3c-5935-4be7-90cf-7fb432a4db27", "started_at": "2026-08-06T01:38:34.928909970Z", "finished_at": "2026-12-25T19:52:49.420676Z", "discovery_id": null, "daemon_version": "0.14.3", "discovery_type": {"type": "Unified", "host_id": "6be44535-29d4-4940-88c3-917ce0d69222", "subnet_ids": null, "scan_settings": {"arp_retries": null, "arp_rate_pps": null, "is_full_scan": false, "scan_rate_pps": null, "use_npcap_arp": false, "arp_scan_cutoff": null, "full_scan_interval": null, "port_scan_batch_size": null, "max_discovery_duration": null, "probe_raw_socket_ports": false, "trust_port_only_detections": false}, "host_naming_fallback": "BestService"}, "last_update_at": "2026-12-25T19:52:49.056470Z", "hosts_discovered": null, "estimated_remaining_secs": null}}	{"type": "Unified", "host_id": "6be44535-29d4-4940-88c3-917ce0d69222", "subnet_ids": null, "scan_settings": {"arp_retries": null, "arp_rate_pps": null, "is_full_scan": false, "scan_rate_pps": null, "use_npcap_arp": false, "arp_scan_cutoff": null, "full_scan_interval": null, "port_scan_batch_size": null, "max_discovery_duration": null, "probe_raw_socket_ports": false, "trust_port_only_detections": false}, "host_naming_fallback": "BestService"}	Discovery	2026-08-06 01:38:34.928909+00	2026-12-25 19:52:49.421658+00	0	f	[]
cc1dd28f-4d85-4e89-aaa9-61335af22a59	b96af724-0f9c-4409-986d-90b1c2c124ff	d9503856-47aa-437a-a435-781c5c8682f1	{"type": "Historical", "results": {"error": "The daemon was idle while the server had it running this scan, and never reported how the scan ended", "phase": "Failed", "reason": "DaemonDroppedSession", "site_id": "b96af724-0f9c-4409-986d-90b1c2c124ff", "progress": 0, "warnings": [], "daemon_id": "d9503856-47aa-437a-a435-781c5c8682f1", "session_id": "9f3bb823-ded6-4cb7-957b-27c4af0ebff2", "started_at": "2026-03-15T19:35:11.987886037Z", "finished_at": "2026-12-25T19:53:01.490186Z", "discovery_id": null, "daemon_version": "0.17.19", "discovery_type": {"type": "Network", "subnet_ids": null, "snmp_credentials": {"daemon_os": null, "ip_overrides": [], "default_credential": null, "default_credential_id": null}, "host_naming_fallback": "BestService"}, "last_update_at": "2026-12-25T19:53:01.103378Z", "hosts_discovered": null, "estimated_remaining_secs": null}}	{"type": "Network", "subnet_ids": null, "snmp_credentials": {"daemon_os": null, "ip_overrides": [], "default_credential": null, "default_credential_id": null}, "host_naming_fallback": "BestService"}	Network Discovery — My Site	2026-03-15 19:35:11.987886+00	2026-12-25 19:53:01.491874+00	0	f	[]
8af86e6f-a5d4-4597-a930-8ee2eb2ff5f6	b96af724-0f9c-4409-986d-90b1c2c124ff	d9503856-47aa-437a-a435-781c5c8682f1	{"type": "Historical", "results": {"error": "The daemon was idle while the server had it running this scan, and never reported how the scan ended", "phase": "Failed", "reason": "DaemonDroppedSession", "site_id": "b96af724-0f9c-4409-986d-90b1c2c124ff", "progress": 0, "warnings": [], "daemon_id": "d9503856-47aa-437a-a435-781c5c8682f1", "session_id": "fe678d3a-c2b0-4ee1-a912-7c07b0b6e1d7", "started_at": "2026-07-01T17:49:50.486612447Z", "finished_at": "2026-12-25T19:52:46.092444Z", "discovery_id": null, "daemon_version": "0.17.1", "discovery_type": {"type": "Unified", "host_id": "28b6b18e-69b9-450c-a795-d14a671bb34f", "subnet_ids": null, "scan_settings": {"arp_retries": null, "arp_rate_pps": null, "is_full_scan": false, "scan_rate_pps": null, "use_npcap_arp": false, "arp_scan_cutoff": null, "full_scan_interval": null, "port_scan_batch_size": null, "max_discovery_duration": null, "probe_raw_socket_ports": false, "trust_port_only_detections": false}, "host_naming_fallback": "BestService"}, "last_update_at": "2026-12-25T19:52:45.700173Z", "hosts_discovered": null, "estimated_remaining_secs": null}}	{"type": "Unified", "host_id": "28b6b18e-69b9-450c-a795-d14a671bb34f", "subnet_ids": null, "scan_settings": {"arp_retries": null, "arp_rate_pps": null, "is_full_scan": false, "scan_rate_pps": null, "use_npcap_arp": false, "arp_scan_cutoff": null, "full_scan_interval": null, "port_scan_batch_size": null, "max_discovery_duration": null, "probe_raw_socket_ports": false, "trust_port_only_detections": false}, "host_naming_fallback": "BestService"}	Discovery	2026-07-01 17:49:50.486612+00	2026-12-25 19:52:46.093414+00	0	f	[]
4d3d2b2b-a924-451f-8410-8303329f58e0	b96af724-0f9c-4409-986d-90b1c2c124ff	d9503856-47aa-437a-a435-781c5c8682f1	{"type": "Historical", "results": {"error": "The daemon was idle while the server had it running this scan, and never reported how the scan ended", "phase": "Failed", "reason": "DaemonDroppedSession", "site_id": "b96af724-0f9c-4409-986d-90b1c2c124ff", "progress": 0, "warnings": [], "daemon_id": "d9503856-47aa-437a-a435-781c5c8682f1", "session_id": "66033bef-e2d0-408f-8ac8-3e973cbad0ab", "started_at": "2026-12-07T15:39:50.949920Z", "finished_at": "2026-12-25T19:52:46.924472Z", "discovery_id": null, "daemon_version": "0.19.0", "discovery_type": {"type": "Unified", "host_id": "a11de3bd-ee55-4d6d-a96a-27c4434634a3", "subnet_ids": null, "scan_settings": {"arp_retries": null, "arp_rate_pps": null, "is_full_scan": false, "scan_rate_pps": null, "use_npcap_arp": false, "arp_scan_cutoff": null, "full_scan_interval": null, "port_scan_batch_size": null, "max_discovery_duration": null, "probe_raw_socket_ports": false, "trust_port_only_detections": false}, "host_naming_fallback": "BestService"}, "last_update_at": "2026-12-25T19:52:46.611077Z", "hosts_discovered": null, "last_activity_at": "2026-12-07T15:39:50.949Z", "estimated_remaining_secs": null}}	{"type": "Unified", "host_id": "a11de3bd-ee55-4d6d-a96a-27c4434634a3", "subnet_ids": null, "scan_settings": {"arp_retries": null, "arp_rate_pps": null, "is_full_scan": false, "scan_rate_pps": null, "use_npcap_arp": false, "arp_scan_cutoff": null, "full_scan_interval": null, "port_scan_batch_size": null, "max_discovery_duration": null, "probe_raw_socket_ports": false, "trust_port_only_detections": false}, "host_naming_fallback": "BestService"}	Discovery	2026-12-07 15:39:50.94992+00	2026-12-25 19:52:46.9254+00	0	f	[]
671d882e-9665-4f78-bbe2-8de651c71039	b96af724-0f9c-4409-986d-90b1c2c124ff	d9503856-47aa-437a-a435-781c5c8682f1	{"type": "Historical", "results": {"error": "The daemon was idle while the server had it running this scan, and never reported how the scan ended", "phase": "Failed", "reason": "DaemonDroppedSession", "site_id": "b96af724-0f9c-4409-986d-90b1c2c124ff", "progress": 0, "warnings": [], "daemon_id": "d9503856-47aa-437a-a435-781c5c8682f1", "session_id": "c9568c2f-1ae3-48c4-9136-6eb8fcd496a8", "started_at": "2026-08-06T01:40:06.139857038Z", "finished_at": "2026-12-25T19:52:49.403193Z", "discovery_id": null, "daemon_version": "0.14.3", "discovery_type": {"type": "Unified", "host_id": "d2ea0ffb-433c-4824-bc41-008482cd88c0", "subnet_ids": null, "scan_settings": {"arp_retries": null, "arp_rate_pps": null, "is_full_scan": false, "scan_rate_pps": null, "use_npcap_arp": false, "arp_scan_cutoff": null, "full_scan_interval": null, "port_scan_batch_size": null, "max_discovery_duration": null, "probe_raw_socket_ports": false, "trust_port_only_detections": false}, "host_naming_fallback": "BestService"}, "last_update_at": "2026-12-25T19:52:49.105558Z", "hosts_discovered": null, "estimated_remaining_secs": null}}	{"type": "Unified", "host_id": "d2ea0ffb-433c-4824-bc41-008482cd88c0", "subnet_ids": null, "scan_settings": {"arp_retries": null, "arp_rate_pps": null, "is_full_scan": false, "scan_rate_pps": null, "use_npcap_arp": false, "arp_scan_cutoff": null, "full_scan_interval": null, "port_scan_batch_size": null, "max_discovery_duration": null, "probe_raw_socket_ports": false, "trust_port_only_detections": false}, "host_naming_fallback": "BestService"}	Discovery	2026-08-06 01:40:06.139857+00	2026-12-25 19:52:49.404004+00	0	f	[]
1df7dc56-b87f-41b8-8ca0-561066436378	b96af724-0f9c-4409-986d-90b1c2c124ff	d9503856-47aa-437a-a435-781c5c8682f1	{"type": "Historical", "results": {"error": "The daemon was idle while the server had it running this scan, and never reported how the scan ended", "phase": "Failed", "reason": "DaemonDroppedSession", "site_id": "b96af724-0f9c-4409-986d-90b1c2c124ff", "progress": 0, "warnings": [], "daemon_id": "d9503856-47aa-437a-a435-781c5c8682f1", "session_id": "3326154e-ed93-4721-9226-b365a900ba24", "started_at": "2026-08-14T17:10:29.182979151Z", "finished_at": "2026-12-25T19:52:52.482843Z", "discovery_id": null, "daemon_version": "0.14.8", "discovery_type": {"type": "Unified", "host_id": "6af9c31b-1876-455a-a2c0-4dcab5710ad7", "subnet_ids": null, "scan_settings": {"arp_retries": null, "arp_rate_pps": null, "is_full_scan": false, "scan_rate_pps": null, "use_npcap_arp": false, "arp_scan_cutoff": null, "full_scan_interval": null, "port_scan_batch_size": null, "max_discovery_duration": null, "probe_raw_socket_ports": false, "trust_port_only_detections": false}, "host_naming_fallback": "BestService"}, "last_update_at": "2026-12-25T19:52:52.195387Z", "hosts_discovered": null, "estimated_remaining_secs": null}}	{"type": "Unified", "host_id": "6af9c31b-1876-455a-a2c0-4dcab5710ad7", "subnet_ids": null, "scan_settings": {"arp_retries": null, "arp_rate_pps": null, "is_full_scan": false, "scan_rate_pps": null, "use_npcap_arp": false, "arp_scan_cutoff": null, "full_scan_interval": null, "port_scan_batch_size": null, "max_discovery_duration": null, "probe_raw_socket_ports": false, "trust_port_only_detections": false}, "host_naming_fallback": "BestService"}	Discovery	2026-08-14 17:10:29.182979+00	2026-12-25 19:52:52.483813+00	0	f	[]
867addca-81ea-4e9a-b302-2536ec437f86	b96af724-0f9c-4409-986d-90b1c2c124ff	d9503856-47aa-437a-a435-781c5c8682f1	{"type": "Historical", "results": {"error": null, "phase": "Cancelled", "reason": "UserCancelled", "site_id": "b96af724-0f9c-4409-986d-90b1c2c124ff", "progress": 0, "warnings": [], "daemon_id": "d9503856-47aa-437a-a435-781c5c8682f1", "session_id": "e0ea6622-5f78-4cc3-b1f9-257946754dd8", "started_at": "2026-03-09T05:29:17.642983004Z", "finished_at": "2026-03-09T05:29:17.643045281Z", "discovery_id": null, "daemon_version": "0.14.17", "discovery_type": {"type": "Network", "subnet_ids": null, "snmp_credentials": {"daemon_os": null, "ip_overrides": [], "default_credential": null, "default_credential_id": null}, "host_naming_fallback": "BestService"}, "last_update_at": "2026-12-25T19:53:04.881254Z", "hosts_discovered": null, "estimated_remaining_secs": null}}	{"type": "Network", "subnet_ids": null, "snmp_credentials": {"daemon_os": null, "ip_overrides": [], "default_credential": null, "default_credential_id": null}, "host_naming_fallback": "BestService"}	Network Discovery — My Site	2026-03-09 05:29:17.642983+00	2026-12-25 19:53:04.882944+00	0	f	[]
17b49a98-4cb8-4823-bad1-1f50dea45a94	b96af724-0f9c-4409-986d-90b1c2c124ff	d9503856-47aa-437a-a435-781c5c8682f1	{"type": "Historical", "results": {"error": "The daemon was idle while the server had it running this scan, and never reported how the scan ended", "phase": "Failed", "reason": "DaemonDroppedSession", "site_id": "b96af724-0f9c-4409-986d-90b1c2c124ff", "progress": 0, "warnings": [], "daemon_id": "d9503856-47aa-437a-a435-781c5c8682f1", "session_id": "bb0bdfdc-1516-4579-a727-079afeb571ea", "started_at": "2026-07-01T17:46:57.844855087Z", "finished_at": "2026-12-25T19:52:46.100934Z", "discovery_id": null, "daemon_version": "0.17.1", "discovery_type": {"type": "Unified", "host_id": "23bba0c3-a3f9-49d7-ac3c-8696037b8b40", "subnet_ids": null, "scan_settings": {"arp_retries": null, "arp_rate_pps": null, "is_full_scan": false, "scan_rate_pps": null, "use_npcap_arp": false, "arp_scan_cutoff": null, "full_scan_interval": null, "port_scan_batch_size": null, "max_discovery_duration": null, "probe_raw_socket_ports": false, "trust_port_only_detections": false}, "host_naming_fallback": "BestService"}, "last_update_at": "2026-12-25T19:52:45.665856Z", "hosts_discovered": null, "estimated_remaining_secs": null}}	{"type": "Unified", "host_id": "23bba0c3-a3f9-49d7-ac3c-8696037b8b40", "subnet_ids": null, "scan_settings": {"arp_retries": null, "arp_rate_pps": null, "is_full_scan": false, "scan_rate_pps": null, "use_npcap_arp": false, "arp_scan_cutoff": null, "full_scan_interval": null, "port_scan_batch_size": null, "max_discovery_duration": null, "probe_raw_socket_ports": false, "trust_port_only_detections": false}, "host_naming_fallback": "BestService"}	Discovery	2026-07-01 17:46:57.844855+00	2026-12-25 19:52:46.101809+00	0	f	[]
021fafd3-0590-4e23-8629-d97b07c96940	b96af724-0f9c-4409-986d-90b1c2c124ff	d9503856-47aa-437a-a435-781c5c8682f1	{"type": "Historical", "results": {"error": "The daemon was idle while the server had it running this scan, and never reported how the scan ended", "phase": "Failed", "reason": "DaemonDroppedSession", "site_id": "b96af724-0f9c-4409-986d-90b1c2c124ff", "progress": 0, "warnings": [], "daemon_id": "d9503856-47aa-437a-a435-781c5c8682f1", "session_id": "ee9f5e06-197c-4fbf-9d68-0ac7d7ec929e", "started_at": "2026-06-28T16:07:05.924226987Z", "finished_at": "2026-12-25T19:52:46.582205Z", "discovery_id": null, "daemon_version": "0.20.3", "discovery_type": {"type": "Unified", "host_id": "8d22037e-273c-4a29-9c5c-cdaaefe74227", "subnet_ids": null, "scan_settings": {"arp_retries": null, "arp_rate_pps": null, "is_full_scan": false, "scan_rate_pps": null, "use_npcap_arp": false, "arp_scan_cutoff": null, "full_scan_interval": null, "port_scan_batch_size": null, "max_discovery_duration": null, "probe_raw_socket_ports": false, "trust_port_only_detections": false}, "host_naming_fallback": "BestService"}, "last_update_at": "2026-12-25T19:52:46.190315Z", "hosts_discovered": null, "estimated_remaining_secs": null}}	{"type": "Unified", "host_id": "8d22037e-273c-4a29-9c5c-cdaaefe74227", "subnet_ids": null, "scan_settings": {"arp_retries": null, "arp_rate_pps": null, "is_full_scan": false, "scan_rate_pps": null, "use_npcap_arp": false, "arp_scan_cutoff": null, "full_scan_interval": null, "port_scan_batch_size": null, "max_discovery_duration": null, "probe_raw_socket_ports": false, "trust_port_only_detections": false}, "host_naming_fallback": "BestService"}	Discovery	2026-06-28 16:07:05.924226+00	2026-12-25 19:52:46.583632+00	0	f	[]
e3e63dae-4a43-4680-bf1b-7ce3e0e98190	b96af724-0f9c-4409-986d-90b1c2c124ff	d9503856-47aa-437a-a435-781c5c8682f1	{"type": "Historical", "results": {"error": "The daemon was idle while the server had it running this scan, and never reported how the scan ended", "phase": "Failed", "reason": "DaemonDroppedSession", "site_id": "b96af724-0f9c-4409-986d-90b1c2c124ff", "progress": 0, "warnings": [], "daemon_id": "d9503856-47aa-437a-a435-781c5c8682f1", "session_id": "68d1cd6d-9bbc-4af3-9202-ecf0db0dee57", "started_at": "2026-08-06T01:43:36.139858287Z", "finished_at": "2026-12-25T19:52:49.394683Z", "discovery_id": null, "daemon_version": "0.14.3", "discovery_type": {"type": "Unified", "host_id": "d2ea0ffb-433c-4824-bc41-008482cd88c0", "subnet_ids": null, "scan_settings": {"arp_retries": null, "arp_rate_pps": null, "is_full_scan": false, "scan_rate_pps": null, "use_npcap_arp": false, "arp_scan_cutoff": null, "full_scan_interval": null, "port_scan_batch_size": null, "max_discovery_duration": null, "probe_raw_socket_ports": false, "trust_port_only_detections": false}, "host_naming_fallback": "BestService"}, "last_update_at": "2026-12-25T19:52:49.110789Z", "hosts_discovered": null, "estimated_remaining_secs": null}}	{"type": "Unified", "host_id": "d2ea0ffb-433c-4824-bc41-008482cd88c0", "subnet_ids": null, "scan_settings": {"arp_retries": null, "arp_rate_pps": null, "is_full_scan": false, "scan_rate_pps": null, "use_npcap_arp": false, "arp_scan_cutoff": null, "full_scan_interval": null, "port_scan_batch_size": null, "max_discovery_duration": null, "probe_raw_socket_ports": false, "trust_port_only_detections": false}, "host_naming_fallback": "BestService"}	Discovery	2026-08-06 01:43:36.139858+00	2026-12-25 19:52:49.395714+00	0	f	[]
a2a56b55-daa4-4ffa-b91e-4cf21ab752d5	b96af724-0f9c-4409-986d-90b1c2c124ff	d9503856-47aa-437a-a435-781c5c8682f1	{"type": "Historical", "results": {"error": "The daemon was idle while the server had it running this scan, and never reported how the scan ended", "phase": "Failed", "reason": "DaemonDroppedSession", "site_id": "b96af724-0f9c-4409-986d-90b1c2c124ff", "progress": 0, "warnings": [], "daemon_id": "d9503856-47aa-437a-a435-781c5c8682f1", "session_id": "69f77b5e-1350-4d55-ae3e-a0aa03bb47cd", "started_at": "2026-08-25T02:50:04.633793664Z", "finished_at": "2026-12-25T19:52:50.478570Z", "discovery_id": null, "daemon_version": "0.17.0", "discovery_type": {"type": "Unified", "host_id": "802b4d69-588c-452a-83c3-1e47ca5d84d1", "subnet_ids": null, "scan_settings": {"arp_retries": null, "arp_rate_pps": null, "is_full_scan": false, "scan_rate_pps": null, "use_npcap_arp": false, "arp_scan_cutoff": null, "full_scan_interval": null, "port_scan_batch_size": null, "max_discovery_duration": null, "probe_raw_socket_ports": false, "trust_port_only_detections": false}, "host_naming_fallback": "BestService"}, "last_update_at": "2026-12-25T19:52:49.875067Z", "hosts_discovered": null, "estimated_remaining_secs": null}}	{"type": "Unified", "host_id": "802b4d69-588c-452a-83c3-1e47ca5d84d1", "subnet_ids": null, "scan_settings": {"arp_retries": null, "arp_rate_pps": null, "is_full_scan": false, "scan_rate_pps": null, "use_npcap_arp": false, "arp_scan_cutoff": null, "full_scan_interval": null, "port_scan_batch_size": null, "max_discovery_duration": null, "probe_raw_socket_ports": false, "trust_port_only_detections": false}, "host_naming_fallback": "BestService"}	Discovery	2026-08-25 02:50:04.633793+00	2026-12-25 19:52:50.479659+00	0	f	[]
96cf3ad3-37bf-4d01-8553-63d3b47e43c0	b96af724-0f9c-4409-986d-90b1c2c124ff	d9503856-47aa-437a-a435-781c5c8682f1	{"type": "Historical", "results": {"error": "The daemon was idle while the server had it running this scan, and never reported how the scan ended", "phase": "Failed", "reason": "DaemonDroppedSession", "site_id": "b96af724-0f9c-4409-986d-90b1c2c124ff", "progress": 0, "warnings": [], "daemon_id": "d9503856-47aa-437a-a435-781c5c8682f1", "session_id": "6740c1be-987b-48e8-b547-871b2ea811c7", "started_at": "2026-10-23T00:17:23.541441434Z", "finished_at": "2026-12-25T19:52:47.254893Z", "discovery_id": null, "daemon_version": "0.14.9", "discovery_type": {"type": "Unified", "host_id": "9134f9b8-a2ca-4af9-9f9d-f98529385af4", "subnet_ids": null, "scan_settings": {"arp_retries": null, "arp_rate_pps": null, "is_full_scan": false, "scan_rate_pps": null, "use_npcap_arp": false, "arp_scan_cutoff": null, "full_scan_interval": null, "port_scan_batch_size": null, "max_discovery_duration": null, "probe_raw_socket_ports": false, "trust_port_only_detections": false}, "host_naming_fallback": "BestService"}, "last_update_at": "2026-12-25T19:52:46.936020Z", "hosts_discovered": null, "estimated_remaining_secs": null}}	{"type": "Unified", "host_id": "9134f9b8-a2ca-4af9-9f9d-f98529385af4", "subnet_ids": null, "scan_settings": {"arp_retries": null, "arp_rate_pps": null, "is_full_scan": false, "scan_rate_pps": null, "use_npcap_arp": false, "arp_scan_cutoff": null, "full_scan_interval": null, "port_scan_batch_size": null, "max_discovery_duration": null, "probe_raw_socket_ports": false, "trust_port_only_detections": false}, "host_naming_fallback": "BestService"}	Discovery	2026-10-23 00:17:23.541441+00	2026-12-25 19:52:47.255937+00	0	f	[]
8e241621-29ac-4523-91cd-74b4568799f3	b96af724-0f9c-4409-986d-90b1c2c124ff	d9503856-47aa-437a-a435-781c5c8682f1	{"type": "Historical", "results": {"error": "The daemon was idle while the server had it running this scan, and never reported how the scan ended", "phase": "Failed", "reason": "DaemonDroppedSession", "site_id": "b96af724-0f9c-4409-986d-90b1c2c124ff", "progress": 0, "warnings": [], "daemon_id": "d9503856-47aa-437a-a435-781c5c8682f1", "session_id": "4db08e28-b456-4951-bd43-585d26cf9421", "started_at": "2026-01-07T19:14:20.246263005Z", "finished_at": "2026-12-25T19:52:50.481723Z", "discovery_id": null, "daemon_version": "0.17.0", "discovery_type": {"type": "Network", "subnet_ids": null, "snmp_credentials": {"daemon_os": null, "ip_overrides": [], "default_credential": null, "default_credential_id": null}, "host_naming_fallback": "BestService"}, "last_update_at": "2026-12-25T19:52:50.198837Z", "hosts_discovered": null, "estimated_remaining_secs": null}}	{"type": "Network", "subnet_ids": null, "snmp_credentials": {"daemon_os": null, "ip_overrides": [], "default_credential": null, "default_credential_id": null}, "host_naming_fallback": "BestService"}	Network Discovery — My Site	2026-01-07 19:14:20.246263+00	2026-12-25 19:52:50.483379+00	0	f	[]
b3873ee2-a3b8-44b2-9bc9-4724424db36c	b96af724-0f9c-4409-986d-90b1c2c124ff	d9503856-47aa-437a-a435-781c5c8682f1	{"type": "Historical", "results": {"error": "The daemon was idle while the server had it running this scan, and never reported how the scan ended", "phase": "Failed", "reason": "DaemonDroppedSession", "site_id": "b96af724-0f9c-4409-986d-90b1c2c124ff", "progress": 0, "warnings": [], "daemon_id": "d9503856-47aa-437a-a435-781c5c8682f1", "session_id": "80837ade-3bd8-4bfa-a94b-ec249e6517fa", "started_at": "2026-03-11T06:19:54.610393414Z", "finished_at": "2026-12-25T19:52:53.510401Z", "discovery_id": null, "daemon_version": "0.17.18", "discovery_type": {"type": "Network", "subnet_ids": null, "snmp_credentials": {"daemon_os": null, "ip_overrides": [], "default_credential": null, "default_credential_id": null}, "host_naming_fallback": "BestService"}, "last_update_at": "2026-12-25T19:52:52.858593Z", "hosts_discovered": null, "estimated_remaining_secs": null}}	{"type": "Network", "subnet_ids": null, "snmp_credentials": {"daemon_os": null, "ip_overrides": [], "default_credential": null, "default_credential_id": null}, "host_naming_fallback": "BestService"}	Network Discovery — My Site	2026-03-11 06:19:54.610393+00	2026-12-25 19:52:53.512108+00	0	f	[]
e7ee9704-7bd8-4ec6-a338-f85fbc2ca97a	b96af724-0f9c-4409-986d-90b1c2c124ff	d9503856-47aa-437a-a435-781c5c8682f1	{"type": "Historical", "results": {"error": "The daemon was idle while the server had it running this scan, and never reported how the scan ended", "phase": "Failed", "reason": "DaemonDroppedSession", "site_id": "b96af724-0f9c-4409-986d-90b1c2c124ff", "progress": 0, "warnings": [], "daemon_id": "d9503856-47aa-437a-a435-781c5c8682f1", "session_id": "b3439cfa-af27-47ae-8b9d-8c79b9d149fa", "started_at": "2026-07-28T03:21:55.956404860Z", "finished_at": "2026-12-25T19:52:54.211561Z", "discovery_id": null, "daemon_version": "0.17.4", "discovery_type": {"type": "Unified", "host_id": "e936ae7b-5e53-48ac-ab95-8478021a9cda", "subnet_ids": null, "scan_settings": {"arp_retries": null, "arp_rate_pps": null, "is_full_scan": false, "scan_rate_pps": null, "use_npcap_arp": false, "arp_scan_cutoff": null, "full_scan_interval": null, "port_scan_batch_size": null, "max_discovery_duration": null, "probe_raw_socket_ports": false, "trust_port_only_detections": false}, "host_naming_fallback": "BestService"}, "last_update_at": "2026-12-25T19:52:53.925891Z", "hosts_discovered": null, "estimated_remaining_secs": null}}	{"type": "Unified", "host_id": "e936ae7b-5e53-48ac-ab95-8478021a9cda", "subnet_ids": null, "scan_settings": {"arp_retries": null, "arp_rate_pps": null, "is_full_scan": false, "scan_rate_pps": null, "use_npcap_arp": false, "arp_scan_cutoff": null, "full_scan_interval": null, "port_scan_batch_size": null, "max_discovery_duration": null, "probe_raw_socket_ports": false, "trust_port_only_detections": false}, "host_naming_fallback": "BestService"}	Discovery	2026-07-28 03:21:55.956404+00	2026-12-25 19:52:54.212565+00	0	f	[]
53a4c12e-45b2-448a-887b-dc74b1548a92	b96af724-0f9c-4409-986d-90b1c2c124ff	d9503856-47aa-437a-a435-781c5c8682f1	{"type": "Historical", "results": {"error": "The daemon was idle while the server had it running this scan, and never reported how the scan ended", "phase": "Failed", "reason": "DaemonDroppedSession", "site_id": "b96af724-0f9c-4409-986d-90b1c2c124ff", "progress": 0, "warnings": [], "daemon_id": "d9503856-47aa-437a-a435-781c5c8682f1", "session_id": "6fa2c508-5f31-44cd-9153-00c853afe9a7", "started_at": "2026-08-25T02:51:38.519652606Z", "finished_at": "2026-12-25T19:52:56.488967Z", "discovery_id": null, "daemon_version": "0.18.1", "discovery_type": {"type": "Unified", "host_id": "0d2cffae-1d39-467b-91f5-fa201d8bec32", "subnet_ids": null, "scan_settings": {"arp_retries": null, "arp_rate_pps": null, "is_full_scan": false, "scan_rate_pps": null, "use_npcap_arp": false, "arp_scan_cutoff": null, "full_scan_interval": null, "port_scan_batch_size": null, "max_discovery_duration": null, "probe_raw_socket_ports": false, "trust_port_only_detections": false}, "host_naming_fallback": "BestService"}, "last_update_at": "2026-12-25T19:52:55.887872Z", "hosts_discovered": null, "estimated_remaining_secs": null}}	{"type": "Unified", "host_id": "0d2cffae-1d39-467b-91f5-fa201d8bec32", "subnet_ids": null, "scan_settings": {"arp_retries": null, "arp_rate_pps": null, "is_full_scan": false, "scan_rate_pps": null, "use_npcap_arp": false, "arp_scan_cutoff": null, "full_scan_interval": null, "port_scan_batch_size": null, "max_discovery_duration": null, "probe_raw_socket_ports": false, "trust_port_only_detections": false}, "host_naming_fallback": "BestService"}	Discovery	2026-08-25 02:51:38.519652+00	2026-12-25 19:52:56.49004+00	0	f	[]
c2655516-22ae-4a2b-8bba-642a268be9bb	b96af724-0f9c-4409-986d-90b1c2c124ff	d9503856-47aa-437a-a435-781c5c8682f1	{"type": "Historical", "results": {"error": "The daemon was idle while the server had it running this scan, and never reported how the scan ended", "phase": "Failed", "reason": "DaemonDroppedSession", "site_id": "b96af724-0f9c-4409-986d-90b1c2c124ff", "progress": 0, "warnings": [], "daemon_id": "d9503856-47aa-437a-a435-781c5c8682f1", "session_id": "ce6f84d7-a1a5-468b-887d-1a0c67e78012", "started_at": "2026-02-28T21:18:57.228697745Z", "finished_at": "2026-12-25T19:52:49.423485Z", "discovery_id": null, "daemon_version": "0.14.3", "discovery_type": {"type": "SelfReport", "host_id": "b52f72ce-8332-4d4f-90a6-596cbbb0ba73"}, "last_update_at": "2026-12-25T19:52:48.674787Z", "hosts_discovered": null, "estimated_remaining_secs": null}}	{"type": "SelfReport", "host_id": "b52f72ce-8332-4d4f-90a6-596cbbb0ba73"}	Self Report — My Site	2026-02-28 21:18:57.228697+00	2026-12-25 19:52:49.424933+00	0	f	[]
aa6b6cde-e98a-4b11-b318-f76d53816de0	b96af724-0f9c-4409-986d-90b1c2c124ff	d9503856-47aa-437a-a435-781c5c8682f1	{"type": "Historical", "results": {"error": "The daemon was idle while the server had it running this scan, and never reported how the scan ended", "phase": "Failed", "reason": "DaemonDroppedSession", "site_id": "b96af724-0f9c-4409-986d-90b1c2c124ff", "progress": 0, "warnings": [], "daemon_id": "d9503856-47aa-437a-a435-781c5c8682f1", "session_id": "8c70cc2e-9120-44c5-8651-e6a5bad04bb9", "started_at": "2026-08-14T17:08:52.205106028Z", "finished_at": "2026-12-25T19:52:52.480182Z", "discovery_id": null, "daemon_version": "0.14.8", "discovery_type": {"type": "Unified", "host_id": "b2d748df-ea85-45ad-8e23-79946b4b5772", "subnet_ids": null, "scan_settings": {"arp_retries": null, "arp_rate_pps": null, "is_full_scan": false, "scan_rate_pps": null, "use_npcap_arp": false, "arp_scan_cutoff": null, "full_scan_interval": null, "port_scan_batch_size": null, "max_discovery_duration": null, "probe_raw_socket_ports": false, "trust_port_only_detections": false}, "host_naming_fallback": "BestService"}, "last_update_at": "2026-12-25T19:52:52.150010Z", "hosts_discovered": null, "estimated_remaining_secs": null}}	{"type": "Unified", "host_id": "b2d748df-ea85-45ad-8e23-79946b4b5772", "subnet_ids": null, "scan_settings": {"arp_retries": null, "arp_rate_pps": null, "is_full_scan": false, "scan_rate_pps": null, "use_npcap_arp": false, "arp_scan_cutoff": null, "full_scan_interval": null, "port_scan_batch_size": null, "max_discovery_duration": null, "probe_raw_socket_ports": false, "trust_port_only_detections": false}, "host_naming_fallback": "BestService"}	Discovery	2026-08-14 17:08:52.205106+00	2026-12-25 19:52:52.481113+00	0	f	[]
6c259326-e8c8-41d7-aa92-6f5dc7012ecb	b96af724-0f9c-4409-986d-90b1c2c124ff	d9503856-47aa-437a-a435-781c5c8682f1	{"type": "Historical", "results": {"error": "The daemon was idle while the server had it running this scan, and never reported how the scan ended", "phase": "Failed", "reason": "DaemonDroppedSession", "site_id": "b96af724-0f9c-4409-986d-90b1c2c124ff", "progress": 0, "warnings": [], "daemon_id": "d9503856-47aa-437a-a435-781c5c8682f1", "session_id": "eb250b58-76a9-4335-a813-c2d71a75e483", "started_at": "2026-02-18T17:07:18.061512748Z", "finished_at": "2026-12-25T19:52:52.485722Z", "discovery_id": null, "daemon_version": "0.14.8", "discovery_type": {"type": "SelfReport", "host_id": "25a3d274-a408-4ec8-b1fd-69eb88c7674d"}, "last_update_at": "2026-12-25T19:52:51.846278Z", "hosts_discovered": null, "estimated_remaining_secs": null}}	{"type": "SelfReport", "host_id": "25a3d274-a408-4ec8-b1fd-69eb88c7674d"}	Self Report — My Site	2026-02-18 17:07:18.061512+00	2026-12-25 19:52:52.487422+00	0	f	[]
3bc66aa3-df33-45d3-b21f-d32cff7d69ac	b96af724-0f9c-4409-986d-90b1c2c124ff	d9503856-47aa-437a-a435-781c5c8682f1	{"type": "Historical", "results": {"error": "The daemon was idle while the server had it running this scan, and never reported how the scan ended", "phase": "Failed", "reason": "DaemonDroppedSession", "site_id": "b96af724-0f9c-4409-986d-90b1c2c124ff", "progress": 0, "warnings": [], "daemon_id": "d9503856-47aa-437a-a435-781c5c8682f1", "session_id": "bbdc17b9-0273-4a91-8a0e-268a6fcf0277", "started_at": "2026-02-26T00:43:32.254923713Z", "finished_at": "2026-12-25T19:52:53.507656Z", "discovery_id": null, "daemon_version": "0.17.18", "discovery_type": {"type": "SelfReport", "host_id": "4c158030-00c1-49eb-b7e2-4e803057a3dd"}, "last_update_at": "2026-12-25T19:52:52.506385Z", "hosts_discovered": null, "estimated_remaining_secs": null}}	{"type": "SelfReport", "host_id": "4c158030-00c1-49eb-b7e2-4e803057a3dd"}	Self Report — My Site	2026-02-26 00:43:32.254923+00	2026-12-25 19:52:53.509332+00	0	f	[]
df9d4831-d4cf-4c13-89f3-f7a7b4b7c06d	b96af724-0f9c-4409-986d-90b1c2c124ff	d9503856-47aa-437a-a435-781c5c8682f1	{"type": "Historical", "results": {"error": "The daemon was idle while the server had it running this scan, and never reported how the scan ended", "phase": "Failed", "reason": "DaemonDroppedSession", "site_id": "b96af724-0f9c-4409-986d-90b1c2c124ff", "progress": 0, "warnings": [], "daemon_id": "d9503856-47aa-437a-a435-781c5c8682f1", "session_id": "24dd8f5a-4866-4462-a9ff-b65cb5a3061a", "started_at": "2026-09-16T20:16:31.390119148Z", "finished_at": "2026-12-25T19:52:57.225555Z", "discovery_id": null, "daemon_version": "0.13.6", "discovery_type": {"type": "Unified", "host_id": "49271e8b-f7ca-452e-94e6-24ce7613e14e", "subnet_ids": null, "scan_settings": {"arp_retries": null, "arp_rate_pps": null, "is_full_scan": false, "scan_rate_pps": null, "use_npcap_arp": false, "arp_scan_cutoff": null, "full_scan_interval": null, "port_scan_batch_size": null, "max_discovery_duration": null, "probe_raw_socket_ports": false, "trust_port_only_detections": false}, "host_naming_fallback": "BestService"}, "last_update_at": "2026-12-25T19:52:56.943441Z", "hosts_discovered": null, "estimated_remaining_secs": null}}	{"type": "Unified", "host_id": "49271e8b-f7ca-452e-94e6-24ce7613e14e", "subnet_ids": null, "scan_settings": {"arp_retries": null, "arp_rate_pps": null, "is_full_scan": false, "scan_rate_pps": null, "use_npcap_arp": false, "arp_scan_cutoff": null, "full_scan_interval": null, "port_scan_batch_size": null, "max_discovery_duration": null, "probe_raw_socket_ports": false, "trust_port_only_detections": false}, "host_naming_fallback": "BestService"}	Discovery	2026-09-16 20:16:31.390119+00	2026-12-25 19:52:57.226666+00	0	f	[]
aa48fdfa-04c5-4665-af93-055ad29f2bd8	b96af724-0f9c-4409-986d-90b1c2c124ff	d9503856-47aa-437a-a435-781c5c8682f1	{"type": "Historical", "results": {"error": "The daemon was idle while the server had it running this scan, and never reported how the scan ended", "phase": "Failed", "reason": "DaemonDroppedSession", "site_id": "b96af724-0f9c-4409-986d-90b1c2c124ff", "progress": 0, "warnings": [], "daemon_id": "d9503856-47aa-437a-a435-781c5c8682f1", "session_id": "47b82122-5cf6-42a8-bf36-f15c9a6582f0", "started_at": "2026-04-28T19:50:40.314334020Z", "finished_at": "2026-12-25T19:52:58.550922Z", "discovery_id": null, "daemon_version": "0.16.1", "discovery_type": {"type": "Unified", "host_id": "689f2fa8-dc17-4321-b680-7af464e5004f", "subnet_ids": null, "scan_settings": {"arp_retries": null, "arp_rate_pps": null, "is_full_scan": false, "scan_rate_pps": null, "use_npcap_arp": false, "arp_scan_cutoff": null, "full_scan_interval": null, "port_scan_batch_size": null, "max_discovery_duration": null, "probe_raw_socket_ports": false, "trust_port_only_detections": false}, "host_naming_fallback": "BestService"}, "last_update_at": "2026-12-25T19:52:58.050815Z", "hosts_discovered": null, "estimated_remaining_secs": null}}	{"type": "Unified", "host_id": "689f2fa8-dc17-4321-b680-7af464e5004f", "subnet_ids": null, "scan_settings": {"arp_retries": null, "arp_rate_pps": null, "is_full_scan": false, "scan_rate_pps": null, "use_npcap_arp": false, "arp_scan_cutoff": null, "full_scan_interval": null, "port_scan_batch_size": null, "max_discovery_duration": null, "probe_raw_socket_ports": false, "trust_port_only_detections": false}, "host_naming_fallback": "BestService"}	Discovery	2026-04-28 19:50:40.314334+00	2026-12-25 19:52:58.552022+00	0	f	[]
5c274d35-9522-46b1-8315-c1149f8b20d5	b96af724-0f9c-4409-986d-90b1c2c124ff	d9503856-47aa-437a-a435-781c5c8682f1	{"type": "Historical", "results": {"error": "The daemon was idle while the server had it running this scan, and never reported how the scan ended", "phase": "Failed", "reason": "DaemonDroppedSession", "site_id": "b96af724-0f9c-4409-986d-90b1c2c124ff", "progress": 0, "warnings": [], "daemon_id": "d9503856-47aa-437a-a435-781c5c8682f1", "session_id": "e8b2155f-5622-4046-aff2-4f8de2f868f0", "started_at": "2026-02-23T01:47:07.653242727Z", "finished_at": "2026-12-25T19:52:49.425771Z", "discovery_id": null, "daemon_version": "0.14.3", "discovery_type": {"type": "SelfReport", "host_id": "49b8f936-67c8-4835-bc8c-5d897e43cdb0"}, "last_update_at": "2026-12-25T19:52:47.620768Z", "hosts_discovered": null, "estimated_remaining_secs": null}}	{"type": "SelfReport", "host_id": "49b8f936-67c8-4835-bc8c-5d897e43cdb0"}	Self Report — My Site	2026-02-23 01:47:07.653242+00	2026-12-25 19:52:49.427497+00	0	f	[]
4f194d81-9431-46ea-b73b-3ecb9a03a81b	b96af724-0f9c-4409-986d-90b1c2c124ff	d9503856-47aa-437a-a435-781c5c8682f1	{"type": "Historical", "results": {"error": "The daemon was idle while the server had it running this scan, and never reported how the scan ended", "phase": "Failed", "reason": "DaemonDroppedSession", "site_id": "b96af724-0f9c-4409-986d-90b1c2c124ff", "progress": 0, "warnings": [], "daemon_id": "d9503856-47aa-437a-a435-781c5c8682f1", "session_id": "bfc425bd-2840-4447-8d67-666671033cd6", "started_at": "2026-06-23T01:20:59.927972592Z", "finished_at": "2026-12-25T19:52:50.974617Z", "discovery_id": null, "daemon_version": "0.19.4", "discovery_type": {"type": "Unified", "host_id": "cf70c05a-1647-4958-806b-ff84119deb9a", "subnet_ids": null, "scan_settings": {"arp_retries": null, "arp_rate_pps": null, "is_full_scan": false, "scan_rate_pps": null, "use_npcap_arp": false, "arp_scan_cutoff": null, "full_scan_interval": null, "port_scan_batch_size": null, "max_discovery_duration": null, "probe_raw_socket_ports": false, "trust_port_only_detections": false}, "host_naming_fallback": "BestService"}, "last_update_at": "2026-12-25T19:52:50.699071Z", "hosts_discovered": null, "estimated_remaining_secs": null}}	{"type": "Unified", "host_id": "cf70c05a-1647-4958-806b-ff84119deb9a", "subnet_ids": null, "scan_settings": {"arp_retries": null, "arp_rate_pps": null, "is_full_scan": false, "scan_rate_pps": null, "use_npcap_arp": false, "arp_scan_cutoff": null, "full_scan_interval": null, "port_scan_batch_size": null, "max_discovery_duration": null, "probe_raw_socket_ports": false, "trust_port_only_detections": false}, "host_naming_fallback": "BestService"}	Discovery	2026-06-23 01:20:59.927972+00	2026-12-25 19:52:50.97566+00	0	f	[]
2961a211-3ae9-4195-ba97-bf4e9523a595	b96af724-0f9c-4409-986d-90b1c2c124ff	d9503856-47aa-437a-a435-781c5c8682f1	{"type": "Historical", "results": {"error": "The daemon was idle while the server had it running this scan, and never reported how the scan ended", "phase": "Failed", "reason": "DaemonDroppedSession", "site_id": "b96af724-0f9c-4409-986d-90b1c2c124ff", "progress": 0, "warnings": [], "daemon_id": "d9503856-47aa-437a-a435-781c5c8682f1", "session_id": "457a544b-3c09-45bf-90d1-ab9e5e4a144d", "started_at": "2026-04-01T14:32:54.762125416Z", "finished_at": "2026-12-25T19:52:51.771236Z", "discovery_id": null, "daemon_version": "0.14.6", "discovery_type": {"type": "Unified", "host_id": "a33f8415-bb39-43da-81c3-dfafa82595da", "subnet_ids": null, "scan_settings": {"arp_retries": null, "arp_rate_pps": null, "is_full_scan": false, "scan_rate_pps": null, "use_npcap_arp": false, "arp_scan_cutoff": null, "full_scan_interval": null, "port_scan_batch_size": null, "max_discovery_duration": null, "probe_raw_socket_ports": false, "trust_port_only_detections": false}, "host_naming_fallback": "BestService"}, "last_update_at": "2026-12-25T19:52:51.337263Z", "hosts_discovered": null, "estimated_remaining_secs": null}}	{"type": "Unified", "host_id": "a33f8415-bb39-43da-81c3-dfafa82595da", "subnet_ids": null, "scan_settings": {"arp_retries": null, "arp_rate_pps": null, "is_full_scan": false, "scan_rate_pps": null, "use_npcap_arp": false, "arp_scan_cutoff": null, "full_scan_interval": null, "port_scan_batch_size": null, "max_discovery_duration": null, "probe_raw_socket_ports": false, "trust_port_only_detections": false}, "host_naming_fallback": "BestService"}	Discovery	2026-04-01 14:32:54.762125+00	2026-12-25 19:52:51.772217+00	0	f	[]
7ee177ae-c3e2-4611-8a48-48fb59d05b6e	b96af724-0f9c-4409-986d-90b1c2c124ff	d9503856-47aa-437a-a435-781c5c8682f1	{"type": "Historical", "results": {"error": "The daemon was idle while the server had it running this scan, and never reported how the scan ended", "phase": "Failed", "reason": "DaemonDroppedSession", "site_id": "b96af724-0f9c-4409-986d-90b1c2c124ff", "progress": 0, "warnings": [], "daemon_id": "d9503856-47aa-437a-a435-781c5c8682f1", "session_id": "34d1feb3-276c-4ea9-b889-7eab39b67a1c", "started_at": "2026-02-23T00:07:49.639240713Z", "finished_at": "2026-12-25T19:52:52.476359Z", "discovery_id": null, "daemon_version": "0.14.8", "discovery_type": {"type": "Network", "subnet_ids": null, "snmp_credentials": {"daemon_os": null, "ip_overrides": [], "default_credential": null, "default_credential_id": null}, "host_naming_fallback": "BestService"}, "last_update_at": "2026-12-25T19:52:51.837133Z", "hosts_discovered": null, "estimated_remaining_secs": null}}	{"type": "Network", "subnet_ids": null, "snmp_credentials": {"daemon_os": null, "ip_overrides": [], "default_credential": null, "default_credential_id": null}, "host_naming_fallback": "BestService"}	Network Discovery — My Site	2026-02-23 00:07:49.63924+00	2026-12-25 19:52:52.478166+00	0	f	[]
d0e39185-530b-4c09-9a4b-01b96b1ea5cc	b96af724-0f9c-4409-986d-90b1c2c124ff	d9503856-47aa-437a-a435-781c5c8682f1	{"type": "Historical", "results": {"error": "The daemon was idle while the server had it running this scan, and never reported how the scan ended", "phase": "Failed", "reason": "DaemonDroppedSession", "site_id": "b96af724-0f9c-4409-986d-90b1c2c124ff", "progress": 0, "warnings": [], "daemon_id": "d9503856-47aa-437a-a435-781c5c8682f1", "session_id": "f9ec8267-d3bb-4170-80d5-9c5a41add7eb", "started_at": "2026-07-28T03:20:23.724249500Z", "finished_at": "2026-12-25T19:52:54.214532Z", "discovery_id": null, "daemon_version": "0.17.4", "discovery_type": {"type": "Unified", "host_id": "24f17e21-d958-4c17-ad9d-3f058f1bfd07", "subnet_ids": null, "scan_settings": {"arp_retries": null, "arp_rate_pps": null, "is_full_scan": false, "scan_rate_pps": null, "use_npcap_arp": false, "arp_scan_cutoff": null, "full_scan_interval": null, "port_scan_batch_size": null, "max_discovery_duration": null, "probe_raw_socket_ports": false, "trust_port_only_detections": false}, "host_naming_fallback": "BestService"}, "last_update_at": "2026-12-25T19:52:53.889520Z", "hosts_discovered": null, "estimated_remaining_secs": null}}	{"type": "Unified", "host_id": "24f17e21-d958-4c17-ad9d-3f058f1bfd07", "subnet_ids": null, "scan_settings": {"arp_retries": null, "arp_rate_pps": null, "is_full_scan": false, "scan_rate_pps": null, "use_npcap_arp": false, "arp_scan_cutoff": null, "full_scan_interval": null, "port_scan_batch_size": null, "max_discovery_duration": null, "probe_raw_socket_ports": false, "trust_port_only_detections": false}, "host_naming_fallback": "BestService"}	Discovery	2026-07-28 03:20:23.724249+00	2026-12-25 19:52:54.21555+00	0	f	[]
72d1e2b9-c51c-4ac0-8275-b63d9e726450	b96af724-0f9c-4409-986d-90b1c2c124ff	d9503856-47aa-437a-a435-781c5c8682f1	{"type": "Historical", "results": {"error": "The daemon was idle while the server had it running this scan, and never reported how the scan ended", "phase": "Failed", "reason": "DaemonDroppedSession", "site_id": "b96af724-0f9c-4409-986d-90b1c2c124ff", "progress": 0, "warnings": [], "daemon_id": "d9503856-47aa-437a-a435-781c5c8682f1", "session_id": "3bba0463-9815-4685-8b2e-93eacc318f67", "started_at": "2026-08-26T01:56:14.716285279Z", "finished_at": "2026-12-25T19:52:50.485160Z", "discovery_id": null, "daemon_version": "0.17.0", "discovery_type": {"type": "Unified", "host_id": "2dc4cb80-0289-41fd-92b7-fc61c77ed3e6", "subnet_ids": null, "scan_settings": {"arp_retries": null, "arp_rate_pps": null, "is_full_scan": false, "scan_rate_pps": null, "use_npcap_arp": false, "arp_scan_cutoff": null, "full_scan_interval": null, "port_scan_batch_size": null, "max_discovery_duration": null, "probe_raw_socket_ports": false, "trust_port_only_detections": false}, "host_naming_fallback": "BestService"}, "last_update_at": "2026-12-25T19:52:49.865886Z", "hosts_discovered": null, "estimated_remaining_secs": null}}	{"type": "Unified", "host_id": "2dc4cb80-0289-41fd-92b7-fc61c77ed3e6", "subnet_ids": null, "scan_settings": {"arp_retries": null, "arp_rate_pps": null, "is_full_scan": false, "scan_rate_pps": null, "use_npcap_arp": false, "arp_scan_cutoff": null, "full_scan_interval": null, "port_scan_batch_size": null, "max_discovery_duration": null, "probe_raw_socket_ports": false, "trust_port_only_detections": false}, "host_naming_fallback": "BestService"}	Discovery	2026-08-26 01:56:14.716285+00	2026-12-25 19:52:50.486208+00	0	f	[]
f5522e18-2225-47fa-b218-b45886cf66d4	b96af724-0f9c-4409-986d-90b1c2c124ff	d9503856-47aa-437a-a435-781c5c8682f1	{"type": "Historical", "results": {"error": "The daemon was idle while the server had it running this scan, and never reported how the scan ended", "phase": "Failed", "reason": "DaemonDroppedSession", "site_id": "b96af724-0f9c-4409-986d-90b1c2c124ff", "progress": 0, "warnings": [], "daemon_id": "d9503856-47aa-437a-a435-781c5c8682f1", "session_id": "adfad9b0-e25d-4bd4-88bc-e0ecc0f3f4a4", "started_at": "2026-01-26T13:51:30.181086877Z", "finished_at": "2026-12-25T19:52:51.774540Z", "discovery_id": null, "daemon_version": "0.14.6", "discovery_type": {"type": "SelfReport", "host_id": "01d97cc8-84d8-4806-877f-52bfd29791f8"}, "last_update_at": "2026-12-25T19:52:51.377648Z", "hosts_discovered": null, "estimated_remaining_secs": null}}	{"type": "SelfReport", "host_id": "01d97cc8-84d8-4806-877f-52bfd29791f8"}	Self Report — My Site	2026-01-26 13:51:30.181086+00	2026-12-25 19:52:51.776151+00	0	f	[]
12b76e60-7ba6-4e90-b22d-62f37193022b	b96af724-0f9c-4409-986d-90b1c2c124ff	d9503856-47aa-437a-a435-781c5c8682f1	{"type": "Historical", "results": {"error": "The daemon was idle while the server had it running this scan, and never reported how the scan ended", "phase": "Failed", "reason": "DaemonDroppedSession", "site_id": "b96af724-0f9c-4409-986d-90b1c2c124ff", "progress": 0, "warnings": [], "daemon_id": "d9503856-47aa-437a-a435-781c5c8682f1", "session_id": "df28970e-d903-4f00-8b2a-1dfa823e410c", "started_at": "2026-07-28T03:25:25.938837651Z", "finished_at": "2026-12-25T19:52:54.217264Z", "discovery_id": null, "daemon_version": "0.17.4", "discovery_type": {"type": "Unified", "host_id": "e936ae7b-5e53-48ac-ab95-8478021a9cda", "subnet_ids": null, "scan_settings": {"arp_retries": null, "arp_rate_pps": null, "is_full_scan": false, "scan_rate_pps": null, "use_npcap_arp": false, "arp_scan_cutoff": null, "full_scan_interval": null, "port_scan_batch_size": null, "max_discovery_duration": null, "probe_raw_socket_ports": false, "trust_port_only_detections": false}, "host_naming_fallback": "BestService"}, "last_update_at": "2026-12-25T19:52:53.930707Z", "hosts_discovered": null, "estimated_remaining_secs": null}}	{"type": "Unified", "host_id": "e936ae7b-5e53-48ac-ab95-8478021a9cda", "subnet_ids": null, "scan_settings": {"arp_retries": null, "arp_rate_pps": null, "is_full_scan": false, "scan_rate_pps": null, "use_npcap_arp": false, "arp_scan_cutoff": null, "full_scan_interval": null, "port_scan_batch_size": null, "max_discovery_duration": null, "probe_raw_socket_ports": false, "trust_port_only_detections": false}, "host_naming_fallback": "BestService"}	Discovery	2026-07-28 03:25:25.938837+00	2026-12-25 19:52:54.218208+00	0	f	[]
4fbbd047-26dd-4c29-b088-a6c4dbfb7e03	b96af724-0f9c-4409-986d-90b1c2c124ff	d9503856-47aa-437a-a435-781c5c8682f1	{"type": "Historical", "results": {"error": "The daemon was idle while the server had it running this scan, and never reported how the scan ended", "phase": "Failed", "reason": "DaemonDroppedSession", "site_id": "b96af724-0f9c-4409-986d-90b1c2c124ff", "progress": 0, "warnings": [], "daemon_id": "d9503856-47aa-437a-a435-781c5c8682f1", "session_id": "8473fe97-6e86-4b62-9b6d-2cd1349deeb8", "started_at": "2026-07-07T22:29:34.241374934Z", "finished_at": "2026-12-25T19:52:54.733233Z", "discovery_id": null, "daemon_version": "0.19.2", "discovery_type": {"type": "Unified", "host_id": "bb32f4ef-dc8e-4c79-89c6-04915971d7b0", "subnet_ids": null, "scan_settings": {"arp_retries": null, "arp_rate_pps": null, "is_full_scan": false, "scan_rate_pps": null, "use_npcap_arp": false, "arp_scan_cutoff": null, "full_scan_interval": null, "port_scan_batch_size": null, "max_discovery_duration": null, "probe_raw_socket_ports": false, "trust_port_only_detections": false}, "host_naming_fallback": "BestService"}, "last_update_at": "2026-12-25T19:52:54.271969Z", "hosts_discovered": null, "estimated_remaining_secs": null}}	{"type": "Unified", "host_id": "bb32f4ef-dc8e-4c79-89c6-04915971d7b0", "subnet_ids": null, "scan_settings": {"arp_retries": null, "arp_rate_pps": null, "is_full_scan": false, "scan_rate_pps": null, "use_npcap_arp": false, "arp_scan_cutoff": null, "full_scan_interval": null, "port_scan_batch_size": null, "max_discovery_duration": null, "probe_raw_socket_ports": false, "trust_port_only_detections": false}, "host_naming_fallback": "BestService"}	Discovery	2026-07-07 22:29:34.241374+00	2026-12-25 19:52:54.734166+00	0	f	[]
a961158b-dc0c-46ea-a4da-d74858ccaa6e	b96af724-0f9c-4409-986d-90b1c2c124ff	d9503856-47aa-437a-a435-781c5c8682f1	{"type": "Historical", "results": {"error": "The daemon was idle while the server had it running this scan, and never reported how the scan ended", "phase": "Failed", "reason": "DaemonDroppedSession", "site_id": "b96af724-0f9c-4409-986d-90b1c2c124ff", "progress": 0, "warnings": [], "daemon_id": "d9503856-47aa-437a-a435-781c5c8682f1", "session_id": "030a56ec-f416-4d7f-864e-fde8841a379c", "started_at": "2026-09-03T17:57:32.046576969Z", "finished_at": "2026-12-25T19:52:55.815511Z", "discovery_id": null, "daemon_version": "0.17.12", "discovery_type": {"type": "Unified", "host_id": "cea1b136-864f-46f0-8684-69205c308fd2", "subnet_ids": null, "scan_settings": {"arp_retries": null, "arp_rate_pps": null, "is_full_scan": false, "scan_rate_pps": null, "use_npcap_arp": false, "arp_scan_cutoff": null, "full_scan_interval": null, "port_scan_batch_size": null, "max_discovery_duration": null, "probe_raw_socket_ports": false, "trust_port_only_detections": false}, "host_naming_fallback": "BestService"}, "last_update_at": "2026-12-25T19:52:55.526602Z", "hosts_discovered": null, "estimated_remaining_secs": null}}	{"type": "Unified", "host_id": "cea1b136-864f-46f0-8684-69205c308fd2", "subnet_ids": null, "scan_settings": {"arp_retries": null, "arp_rate_pps": null, "is_full_scan": false, "scan_rate_pps": null, "use_npcap_arp": false, "arp_scan_cutoff": null, "full_scan_interval": null, "port_scan_batch_size": null, "max_discovery_duration": null, "probe_raw_socket_ports": false, "trust_port_only_detections": false}, "host_naming_fallback": "BestService"}	Discovery	2026-09-03 17:57:32.046576+00	2026-12-25 19:52:55.816599+00	0	f	[]
0bec7695-d463-431f-af89-af9ff7f8058e	b96af724-0f9c-4409-986d-90b1c2c124ff	d9503856-47aa-437a-a435-781c5c8682f1	{"type": "Historical", "results": {"error": "The daemon was idle while the server had it running this scan, and never reported how the scan ended", "phase": "Failed", "reason": "DaemonDroppedSession", "site_id": "b96af724-0f9c-4409-986d-90b1c2c124ff", "progress": 0, "warnings": [], "daemon_id": "d9503856-47aa-437a-a435-781c5c8682f1", "session_id": "faf2ae16-9ccd-4ba2-8be6-077b30ff3ae7", "started_at": "2026-08-26T01:59:44.730528896Z", "finished_at": "2026-12-25T19:52:50.491158Z", "discovery_id": null, "daemon_version": "0.17.0", "discovery_type": {"type": "Unified", "host_id": "2dc4cb80-0289-41fd-92b7-fc61c77ed3e6", "subnet_ids": null, "scan_settings": {"arp_retries": null, "arp_rate_pps": null, "is_full_scan": false, "scan_rate_pps": null, "use_npcap_arp": false, "arp_scan_cutoff": null, "full_scan_interval": null, "port_scan_batch_size": null, "max_discovery_duration": null, "probe_raw_socket_ports": false, "trust_port_only_detections": false}, "host_naming_fallback": "BestService"}, "last_update_at": "2026-12-25T19:52:49.870449Z", "hosts_discovered": null, "estimated_remaining_secs": null}}	{"type": "Unified", "host_id": "2dc4cb80-0289-41fd-92b7-fc61c77ed3e6", "subnet_ids": null, "scan_settings": {"arp_retries": null, "arp_rate_pps": null, "is_full_scan": false, "scan_rate_pps": null, "use_npcap_arp": false, "arp_scan_cutoff": null, "full_scan_interval": null, "port_scan_batch_size": null, "max_discovery_duration": null, "probe_raw_socket_ports": false, "trust_port_only_detections": false}, "host_naming_fallback": "BestService"}	Discovery	2026-08-26 01:59:44.730528+00	2026-12-25 19:52:50.492119+00	0	f	[]
b1e66a5b-1630-4aff-b2b3-f21c1de015ee	b96af724-0f9c-4409-986d-90b1c2c124ff	d9503856-47aa-437a-a435-781c5c8682f1	{"type": "Historical", "results": {"error": "The daemon was idle while the server had it running this scan, and never reported how the scan ended", "phase": "Failed", "reason": "DaemonDroppedSession", "site_id": "b96af724-0f9c-4409-986d-90b1c2c124ff", "progress": 0, "warnings": [], "daemon_id": "d9503856-47aa-437a-a435-781c5c8682f1", "session_id": "f1a2c4ba-d124-4b5d-9448-729e2a28c186", "started_at": "2026-06-23T01:16:12.751429360Z", "finished_at": "2026-12-25T19:52:50.977532Z", "discovery_id": null, "daemon_version": "0.19.4", "discovery_type": {"type": "Unified", "host_id": "27a3457e-4127-4ee5-96e3-ba617595159b", "subnet_ids": null, "scan_settings": {"arp_retries": null, "arp_rate_pps": null, "is_full_scan": false, "scan_rate_pps": null, "use_npcap_arp": false, "arp_scan_cutoff": null, "full_scan_interval": null, "port_scan_batch_size": null, "max_discovery_duration": null, "probe_raw_socket_ports": false, "trust_port_only_detections": false}, "host_naming_fallback": "BestService"}, "last_update_at": "2026-12-25T19:52:50.513287Z", "hosts_discovered": null, "estimated_remaining_secs": null}}	{"type": "Unified", "host_id": "27a3457e-4127-4ee5-96e3-ba617595159b", "subnet_ids": null, "scan_settings": {"arp_retries": null, "arp_rate_pps": null, "is_full_scan": false, "scan_rate_pps": null, "use_npcap_arp": false, "arp_scan_cutoff": null, "full_scan_interval": null, "port_scan_batch_size": null, "max_discovery_duration": null, "probe_raw_socket_ports": false, "trust_port_only_detections": false}, "host_naming_fallback": "BestService"}	Discovery	2026-06-23 01:16:12.751429+00	2026-12-25 19:52:50.978507+00	0	f	[]
6a9224b5-a405-4a44-b8f5-12a9b10635f7	b96af724-0f9c-4409-986d-90b1c2c124ff	d9503856-47aa-437a-a435-781c5c8682f1	{"type": "Historical", "results": {"error": "The daemon was idle while the server had it running this scan, and never reported how the scan ended", "phase": "Failed", "reason": "DaemonDroppedSession", "site_id": "b96af724-0f9c-4409-986d-90b1c2c124ff", "progress": 0, "warnings": [], "daemon_id": "d9503856-47aa-437a-a435-781c5c8682f1", "session_id": "cd16f43c-4365-49c5-8fee-d081f3b53cd9", "started_at": "2026-02-23T00:07:19.655637880Z", "finished_at": "2026-12-25T19:52:52.473340Z", "discovery_id": null, "daemon_version": "0.14.8", "discovery_type": {"type": "SelfReport", "host_id": "abd72866-b3c5-4e9a-89f6-491d6af2797b"}, "last_update_at": "2026-12-25T19:52:51.796021Z", "hosts_discovered": null, "estimated_remaining_secs": null}}	{"type": "SelfReport", "host_id": "abd72866-b3c5-4e9a-89f6-491d6af2797b"}	Self Report — My Site	2026-02-23 00:07:19.655637+00	2026-12-25 19:52:52.475225+00	0	f	[]
dc7160e9-ad3e-40d7-afc7-a586446834ca	b96af724-0f9c-4409-986d-90b1c2c124ff	d9503856-47aa-437a-a435-781c5c8682f1	{"type": "Historical", "results": {"error": "The daemon was idle while the server had it running this scan, and never reported how the scan ended", "phase": "Failed", "reason": "DaemonDroppedSession", "site_id": "b96af724-0f9c-4409-986d-90b1c2c124ff", "progress": 0, "warnings": [], "daemon_id": "d9503856-47aa-437a-a435-781c5c8682f1", "session_id": "7ad7978f-e4a7-4518-bb77-8a4c8c1dd0c6", "started_at": "2026-07-07T22:27:42.015566135Z", "finished_at": "2026-12-25T19:52:54.730313Z", "discovery_id": null, "daemon_version": "0.19.2", "discovery_type": {"type": "Unified", "host_id": "079502fe-1a72-44a6-ab38-040ead1355fb", "subnet_ids": null, "scan_settings": {"arp_retries": null, "arp_rate_pps": null, "is_full_scan": false, "scan_rate_pps": null, "use_npcap_arp": false, "arp_scan_cutoff": null, "full_scan_interval": null, "port_scan_batch_size": null, "max_discovery_duration": null, "probe_raw_socket_ports": false, "trust_port_only_detections": false}, "host_naming_fallback": "BestService"}, "last_update_at": "2026-12-25T19:52:54.236212Z", "hosts_discovered": null, "estimated_remaining_secs": null}}	{"type": "Unified", "host_id": "079502fe-1a72-44a6-ab38-040ead1355fb", "subnet_ids": null, "scan_settings": {"arp_retries": null, "arp_rate_pps": null, "is_full_scan": false, "scan_rate_pps": null, "use_npcap_arp": false, "arp_scan_cutoff": null, "full_scan_interval": null, "port_scan_batch_size": null, "max_discovery_duration": null, "probe_raw_socket_ports": false, "trust_port_only_detections": false}, "host_naming_fallback": "BestService"}	Discovery	2026-07-07 22:27:42.015566+00	2026-12-25 19:52:54.73131+00	0	f	[]
e55307de-4f34-42f2-b54c-5cd75f00d40e	b96af724-0f9c-4409-986d-90b1c2c124ff	d9503856-47aa-437a-a435-781c5c8682f1	{"type": "Historical", "results": {"error": "The daemon was idle while the server had it running this scan, and never reported how the scan ended", "phase": "Failed", "reason": "DaemonDroppedSession", "site_id": "b96af724-0f9c-4409-986d-90b1c2c124ff", "progress": 0, "warnings": [], "daemon_id": "d9503856-47aa-437a-a435-781c5c8682f1", "session_id": "9d715165-15d9-4c53-8eeb-adadd14656ec", "started_at": "2026-10-26T16:01:31.798722266Z", "finished_at": "2026-12-25T19:52:55.083051Z", "discovery_id": null, "daemon_version": "0.14.15", "discovery_type": {"type": "Unified", "host_id": "9b66035e-43fc-4de9-a9fa-9febda413452", "subnet_ids": null, "scan_settings": {"arp_retries": null, "arp_rate_pps": null, "is_full_scan": false, "scan_rate_pps": null, "use_npcap_arp": false, "arp_scan_cutoff": null, "full_scan_interval": null, "port_scan_batch_size": null, "max_discovery_duration": null, "probe_raw_socket_ports": false, "trust_port_only_detections": false}, "host_naming_fallback": "BestService"}, "last_update_at": "2026-12-25T19:52:54.745171Z", "hosts_discovered": null, "estimated_remaining_secs": null}}	{"type": "Unified", "host_id": "9b66035e-43fc-4de9-a9fa-9febda413452", "subnet_ids": null, "scan_settings": {"arp_retries": null, "arp_rate_pps": null, "is_full_scan": false, "scan_rate_pps": null, "use_npcap_arp": false, "arp_scan_cutoff": null, "full_scan_interval": null, "port_scan_batch_size": null, "max_discovery_duration": null, "probe_raw_socket_ports": false, "trust_port_only_detections": false}, "host_naming_fallback": "BestService"}	Discovery	2026-10-26 16:01:31.798722+00	2026-12-25 19:52:55.084078+00	0	f	[]
ff006708-3900-4edb-ac12-f876acb2e2b7	b96af724-0f9c-4409-986d-90b1c2c124ff	d9503856-47aa-437a-a435-781c5c8682f1	{"type": "Historical", "results": {"error": "The daemon was idle while the server had it running this scan, and never reported how the scan ended", "phase": "Failed", "reason": "DaemonDroppedSession", "site_id": "b96af724-0f9c-4409-986d-90b1c2c124ff", "progress": 0, "warnings": [], "daemon_id": "d9503856-47aa-437a-a435-781c5c8682f1", "session_id": "2f915185-76ea-4a3a-8f81-7ca0298ae158", "started_at": "2026-04-01T14:37:31.554938919Z", "finished_at": "2026-12-25T19:52:51.777189Z", "discovery_id": null, "daemon_version": "0.14.6", "discovery_type": {"type": "Unified", "host_id": "2a69c4df-31b5-4490-adc9-01e591b9f974", "subnet_ids": null, "scan_settings": {"arp_retries": null, "arp_rate_pps": null, "is_full_scan": false, "scan_rate_pps": null, "use_npcap_arp": false, "arp_scan_cutoff": null, "full_scan_interval": null, "port_scan_batch_size": null, "max_discovery_duration": null, "probe_raw_socket_ports": false, "trust_port_only_detections": false}, "host_naming_fallback": "BestService"}, "last_update_at": "2026-12-25T19:52:51.398420Z", "hosts_discovered": null, "estimated_remaining_secs": null}}	{"type": "Unified", "host_id": "2a69c4df-31b5-4490-adc9-01e591b9f974", "subnet_ids": null, "scan_settings": {"arp_retries": null, "arp_rate_pps": null, "is_full_scan": false, "scan_rate_pps": null, "use_npcap_arp": false, "arp_scan_cutoff": null, "full_scan_interval": null, "port_scan_batch_size": null, "max_discovery_duration": null, "probe_raw_socket_ports": false, "trust_port_only_detections": false}, "host_naming_fallback": "BestService"}	Discovery	2026-04-01 14:37:31.554938+00	2026-12-25 19:52:51.778183+00	0	f	[]
e6357474-ae36-4123-b1fa-a96dc0806645	b96af724-0f9c-4409-986d-90b1c2c124ff	d9503856-47aa-437a-a435-781c5c8682f1	{"type": "Historical", "results": {"error": "The daemon was idle while the server had it running this scan, and never reported how the scan ended", "phase": "Failed", "reason": "DaemonDroppedSession", "site_id": "b96af724-0f9c-4409-986d-90b1c2c124ff", "progress": 0, "warnings": [], "daemon_id": "d9503856-47aa-437a-a435-781c5c8682f1", "session_id": "00342129-a6d7-490e-84ba-2bd11b17a768", "started_at": "2026-02-26T00:44:02.257915046Z", "finished_at": "2026-12-25T19:52:53.513910Z", "discovery_id": null, "daemon_version": "0.17.18", "discovery_type": {"type": "Network", "subnet_ids": null, "snmp_credentials": {"daemon_os": null, "ip_overrides": [], "default_credential": null, "default_credential_id": null}, "host_naming_fallback": "BestService"}, "last_update_at": "2026-12-25T19:52:52.547595Z", "hosts_discovered": null, "estimated_remaining_secs": null}}	{"type": "Network", "subnet_ids": null, "snmp_credentials": {"daemon_os": null, "ip_overrides": [], "default_credential": null, "default_credential_id": null}, "host_naming_fallback": "BestService"}	Network Discovery — My Site	2026-02-26 00:44:02.257915+00	2026-12-25 19:52:53.515491+00	0	f	[]
d02e3bae-7469-42c2-bbc4-be40074441ac	b96af724-0f9c-4409-986d-90b1c2c124ff	d9503856-47aa-437a-a435-781c5c8682f1	{"type": "Historical", "results": {"error": "The daemon was idle while the server had it running this scan, and never reported how the scan ended", "phase": "Failed", "reason": "DaemonDroppedSession", "site_id": "b96af724-0f9c-4409-986d-90b1c2c124ff", "progress": 0, "warnings": [], "daemon_id": "d9503856-47aa-437a-a435-781c5c8682f1", "session_id": "c540d032-e83e-4050-ab10-97635f0968a2", "started_at": "2026-10-01T04:07:23.928243114Z", "finished_at": "2026-12-25T19:52:53.870821Z", "discovery_id": null, "daemon_version": "0.17.6", "discovery_type": {"type": "Unified", "host_id": "74639d80-f428-433e-8ecc-d7de25ca8e25", "subnet_ids": null, "scan_settings": {"arp_retries": null, "arp_rate_pps": null, "is_full_scan": false, "scan_rate_pps": null, "use_npcap_arp": false, "arp_scan_cutoff": null, "full_scan_interval": null, "port_scan_batch_size": null, "max_discovery_duration": null, "probe_raw_socket_ports": false, "trust_port_only_detections": false}, "host_naming_fallback": "BestService"}, "last_update_at": "2026-12-25T19:52:53.595479Z", "hosts_discovered": null, "estimated_remaining_secs": null}}	{"type": "Unified", "host_id": "74639d80-f428-433e-8ecc-d7de25ca8e25", "subnet_ids": null, "scan_settings": {"arp_retries": null, "arp_rate_pps": null, "is_full_scan": false, "scan_rate_pps": null, "use_npcap_arp": false, "arp_scan_cutoff": null, "full_scan_interval": null, "port_scan_batch_size": null, "max_discovery_duration": null, "probe_raw_socket_ports": false, "trust_port_only_detections": false}, "host_naming_fallback": "BestService"}	Discovery	2026-10-01 04:07:23.928243+00	2026-12-25 19:52:53.87183+00	0	f	[]
1ba5cc82-5a7d-4c91-83e7-8022f39585d9	b96af724-0f9c-4409-986d-90b1c2c124ff	d9503856-47aa-437a-a435-781c5c8682f1	{"type": "Historical", "results": {"error": "The daemon was idle while the server had it running this scan, and never reported how the scan ended", "phase": "Failed", "reason": "DaemonDroppedSession", "site_id": "b96af724-0f9c-4409-986d-90b1c2c124ff", "progress": 0, "warnings": [], "daemon_id": "d9503856-47aa-437a-a435-781c5c8682f1", "session_id": "21fc2969-cba5-46cf-b381-1978e0c2959e", "started_at": "2026-09-03T17:55:43.577416616Z", "finished_at": "2026-12-25T19:52:55.821095Z", "discovery_id": null, "daemon_version": "0.17.12", "discovery_type": {"type": "Unified", "host_id": "3fd2970b-7217-4821-8bd7-6985174b6a22", "subnet_ids": null, "scan_settings": {"arp_retries": null, "arp_rate_pps": null, "is_full_scan": false, "scan_rate_pps": null, "use_npcap_arp": false, "arp_scan_cutoff": null, "full_scan_interval": null, "port_scan_batch_size": null, "max_discovery_duration": null, "probe_raw_socket_ports": false, "trust_port_only_detections": false}, "host_naming_fallback": "BestService"}, "last_update_at": "2026-12-25T19:52:55.463644Z", "hosts_discovered": null, "estimated_remaining_secs": null}}	{"type": "Unified", "host_id": "3fd2970b-7217-4821-8bd7-6985174b6a22", "subnet_ids": null, "scan_settings": {"arp_retries": null, "arp_rate_pps": null, "is_full_scan": false, "scan_rate_pps": null, "use_npcap_arp": false, "arp_scan_cutoff": null, "full_scan_interval": null, "port_scan_batch_size": null, "max_discovery_duration": null, "probe_raw_socket_ports": false, "trust_port_only_detections": false}, "host_naming_fallback": "BestService"}	Discovery	2026-09-03 17:55:43.577416+00	2026-12-25 19:52:55.822072+00	0	f	[]
c2c59597-3343-4314-9d28-67fe1dd1fb7c	b96af724-0f9c-4409-986d-90b1c2c124ff	d9503856-47aa-437a-a435-781c5c8682f1	{"type": "Historical", "results": {"error": "The daemon was idle while the server had it running this scan, and never reported how the scan ended", "phase": "Failed", "reason": "DaemonDroppedSession", "site_id": "b96af724-0f9c-4409-986d-90b1c2c124ff", "progress": 0, "warnings": [], "daemon_id": "d9503856-47aa-437a-a435-781c5c8682f1", "session_id": "72d38ac6-a392-41f5-96f5-17c22a19e8f5", "started_at": "2026-03-06T23:21:08.018383672Z", "finished_at": "2026-12-25T19:52:55.826498Z", "discovery_id": null, "daemon_version": "0.17.12", "discovery_type": {"type": "Network", "subnet_ids": null, "snmp_credentials": {"daemon_os": null, "ip_overrides": [], "default_credential": null, "default_credential_id": null}, "host_naming_fallback": "BestService"}, "last_update_at": "2026-12-25T19:52:55.143378Z", "hosts_discovered": null, "estimated_remaining_secs": null}}	{"type": "Network", "subnet_ids": null, "snmp_credentials": {"daemon_os": null, "ip_overrides": [], "default_credential": null, "default_credential_id": null}, "host_naming_fallback": "BestService"}	Network Discovery — My Site	2026-03-06 23:21:08.018383+00	2026-12-25 19:52:55.828373+00	0	f	[]
be3be608-f523-48cd-b710-b71233e1f3c1	b96af724-0f9c-4409-986d-90b1c2c124ff	d9503856-47aa-437a-a435-781c5c8682f1	{"type": "Historical", "results": {"error": "The daemon was idle while the server had it running this scan, and never reported how the scan ended", "phase": "Failed", "reason": "DaemonDroppedSession", "site_id": "b96af724-0f9c-4409-986d-90b1c2c124ff", "progress": 0, "warnings": [], "daemon_id": "d9503856-47aa-437a-a435-781c5c8682f1", "session_id": "f36e9f5f-c1e1-4f52-b2b1-2de3128ff92c", "started_at": "2026-08-14T17:13:59.174760436Z", "finished_at": "2026-12-25T19:52:52.488271Z", "discovery_id": null, "daemon_version": "0.14.8", "discovery_type": {"type": "Unified", "host_id": "6af9c31b-1876-455a-a2c0-4dcab5710ad7", "subnet_ids": null, "scan_settings": {"arp_retries": null, "arp_rate_pps": null, "is_full_scan": false, "scan_rate_pps": null, "use_npcap_arp": false, "arp_scan_cutoff": null, "full_scan_interval": null, "port_scan_batch_size": null, "max_discovery_duration": null, "probe_raw_socket_ports": false, "trust_port_only_detections": false}, "host_naming_fallback": "BestService"}, "last_update_at": "2026-12-25T19:52:52.200134Z", "hosts_discovered": null, "estimated_remaining_secs": null}}	{"type": "Unified", "host_id": "6af9c31b-1876-455a-a2c0-4dcab5710ad7", "subnet_ids": null, "scan_settings": {"arp_retries": null, "arp_rate_pps": null, "is_full_scan": false, "scan_rate_pps": null, "use_npcap_arp": false, "arp_scan_cutoff": null, "full_scan_interval": null, "port_scan_batch_size": null, "max_discovery_duration": null, "probe_raw_socket_ports": false, "trust_port_only_detections": false}, "host_naming_fallback": "BestService"}	Discovery	2026-08-14 17:13:59.17476+00	2026-12-25 19:52:52.489176+00	0	f	[]
ab02ff3c-bdf1-4aba-bef2-e128a7460e10	b96af724-0f9c-4409-986d-90b1c2c124ff	d9503856-47aa-437a-a435-781c5c8682f1	{"type": "Historical", "results": {"error": "The daemon was idle while the server had it running this scan, and never reported how the scan ended", "phase": "Failed", "reason": "DaemonDroppedSession", "site_id": "b96af724-0f9c-4409-986d-90b1c2c124ff", "progress": 0, "warnings": [], "daemon_id": "d9503856-47aa-437a-a435-781c5c8682f1", "session_id": "075ee07b-1779-47db-8c94-50c17ce5f66d", "started_at": "2026-10-01T04:03:53.917292009Z", "finished_at": "2026-12-25T19:52:53.864820Z", "discovery_id": null, "daemon_version": "0.17.6", "discovery_type": {"type": "Unified", "host_id": "74639d80-f428-433e-8ecc-d7de25ca8e25", "subnet_ids": null, "scan_settings": {"arp_retries": null, "arp_rate_pps": null, "is_full_scan": false, "scan_rate_pps": null, "use_npcap_arp": false, "arp_scan_cutoff": null, "full_scan_interval": null, "port_scan_batch_size": null, "max_discovery_duration": null, "probe_raw_socket_ports": false, "trust_port_only_detections": false}, "host_naming_fallback": "BestService"}, "last_update_at": "2026-12-25T19:52:53.590786Z", "hosts_discovered": null, "estimated_remaining_secs": null}}	{"type": "Unified", "host_id": "74639d80-f428-433e-8ecc-d7de25ca8e25", "subnet_ids": null, "scan_settings": {"arp_retries": null, "arp_rate_pps": null, "is_full_scan": false, "scan_rate_pps": null, "use_npcap_arp": false, "arp_scan_cutoff": null, "full_scan_interval": null, "port_scan_batch_size": null, "max_discovery_duration": null, "probe_raw_socket_ports": false, "trust_port_only_detections": false}, "host_naming_fallback": "BestService"}	Discovery	2026-10-01 04:03:53.917292+00	2026-12-25 19:52:53.865919+00	0	f	[]
d70c2af0-8c24-4f06-ad34-7953f387583c	b96af724-0f9c-4409-986d-90b1c2c124ff	d9503856-47aa-437a-a435-781c5c8682f1	{"type": "Historical", "results": {"error": "The daemon was idle while the server had it running this scan, and never reported how the scan ended", "phase": "Failed", "reason": "DaemonDroppedSession", "site_id": "b96af724-0f9c-4409-986d-90b1c2c124ff", "progress": 0, "warnings": [], "daemon_id": "d9503856-47aa-437a-a435-781c5c8682f1", "session_id": "feba9c5a-f04c-4e5c-97cd-994c4dffc382", "started_at": "2026-07-07T22:32:35.373947919Z", "finished_at": "2026-12-25T19:52:54.727071Z", "discovery_id": null, "daemon_version": "0.19.2", "discovery_type": {"type": "Unified", "host_id": "f1a03331-5149-4a21-91ed-42d9fd821651", "subnet_ids": null, "scan_settings": {"arp_retries": null, "arp_rate_pps": null, "is_full_scan": false, "scan_rate_pps": null, "use_npcap_arp": false, "arp_scan_cutoff": null, "full_scan_interval": null, "port_scan_batch_size": null, "max_discovery_duration": null, "probe_raw_socket_ports": false, "trust_port_only_detections": false}, "host_naming_fallback": "BestService"}, "last_update_at": "2026-12-25T19:52:54.401195Z", "hosts_discovered": null, "estimated_remaining_secs": null}}	{"type": "Unified", "host_id": "f1a03331-5149-4a21-91ed-42d9fd821651", "subnet_ids": null, "scan_settings": {"arp_retries": null, "arp_rate_pps": null, "is_full_scan": false, "scan_rate_pps": null, "use_npcap_arp": false, "arp_scan_cutoff": null, "full_scan_interval": null, "port_scan_batch_size": null, "max_discovery_duration": null, "probe_raw_socket_ports": false, "trust_port_only_detections": false}, "host_naming_fallback": "BestService"}	Discovery	2026-07-07 22:32:35.373947+00	2026-12-25 19:52:54.728184+00	0	f	[]
658d8949-0eca-49b5-984e-b71ef48efb15	b96af724-0f9c-4409-986d-90b1c2c124ff	d9503856-47aa-437a-a435-781c5c8682f1	{"type": "Historical", "results": {"error": "The daemon was idle while the server had it running this scan, and never reported how the scan ended", "phase": "Failed", "reason": "DaemonDroppedSession", "site_id": "b96af724-0f9c-4409-986d-90b1c2c124ff", "progress": 0, "warnings": [], "daemon_id": "d9503856-47aa-437a-a435-781c5c8682f1", "session_id": "d7b0c883-f1dd-45b9-8008-cb06d0194514", "started_at": "2026-10-14T05:43:36.061177700Z", "finished_at": "2026-12-25T19:52:56.852546Z", "discovery_id": null, "daemon_version": "0.17.16", "discovery_type": {"type": "Unified", "host_id": "d4dabb79-eb99-4045-8687-9ca8bd1e797a", "subnet_ids": null, "scan_settings": {"arp_retries": null, "arp_rate_pps": null, "is_full_scan": false, "scan_rate_pps": null, "use_npcap_arp": false, "arp_scan_cutoff": null, "full_scan_interval": null, "port_scan_batch_size": null, "max_discovery_duration": null, "probe_raw_socket_ports": false, "trust_port_only_detections": false}, "host_naming_fallback": "BestService"}, "last_update_at": "2026-12-25T19:52:56.509937Z", "hosts_discovered": null, "estimated_remaining_secs": null}}	{"type": "Unified", "host_id": "d4dabb79-eb99-4045-8687-9ca8bd1e797a", "subnet_ids": null, "scan_settings": {"arp_retries": null, "arp_rate_pps": null, "is_full_scan": false, "scan_rate_pps": null, "use_npcap_arp": false, "arp_scan_cutoff": null, "full_scan_interval": null, "port_scan_batch_size": null, "max_discovery_duration": null, "probe_raw_socket_ports": false, "trust_port_only_detections": false}, "host_naming_fallback": "BestService"}	Discovery	2026-10-14 05:43:36.061177+00	2026-12-25 19:52:56.853518+00	0	f	[]
13e061b1-ddd9-4237-bde7-8c64bb4ad0d0	b96af724-0f9c-4409-986d-90b1c2c124ff	d9503856-47aa-437a-a435-781c5c8682f1	{"type": "Historical", "results": {"error": "The daemon was idle while the server had it running this scan, and never reported how the scan ended", "phase": "Failed", "reason": "DaemonDroppedSession", "site_id": "b96af724-0f9c-4409-986d-90b1c2c124ff", "progress": 0, "warnings": [], "daemon_id": "d9503856-47aa-437a-a435-781c5c8682f1", "session_id": "cbdca757-31a8-4a33-b45a-5ad52b4de60b", "started_at": "2026-10-01T04:02:39.535834801Z", "finished_at": "2026-12-25T19:52:53.867884Z", "discovery_id": null, "daemon_version": "0.17.6", "discovery_type": {"type": "Unified", "host_id": "bd69aa7e-1ffb-4e1d-8ac6-adc468be6771", "subnet_ids": null, "scan_settings": {"arp_retries": null, "arp_rate_pps": null, "is_full_scan": false, "scan_rate_pps": null, "use_npcap_arp": false, "arp_scan_cutoff": null, "full_scan_interval": null, "port_scan_batch_size": null, "max_discovery_duration": null, "probe_raw_socket_ports": false, "trust_port_only_detections": false}, "host_naming_fallback": "BestService"}, "last_update_at": "2026-12-25T19:52:53.525948Z", "hosts_discovered": null, "estimated_remaining_secs": null}}	{"type": "Unified", "host_id": "bd69aa7e-1ffb-4e1d-8ac6-adc468be6771", "subnet_ids": null, "scan_settings": {"arp_retries": null, "arp_rate_pps": null, "is_full_scan": false, "scan_rate_pps": null, "use_npcap_arp": false, "arp_scan_cutoff": null, "full_scan_interval": null, "port_scan_batch_size": null, "max_discovery_duration": null, "probe_raw_socket_ports": false, "trust_port_only_detections": false}, "host_naming_fallback": "BestService"}	Discovery	2026-10-01 04:02:39.535834+00	2026-12-25 19:52:53.868886+00	0	f	[]
7664788e-b25e-40eb-b07e-3c31f7d03c53	b96af724-0f9c-4409-986d-90b1c2c124ff	d9503856-47aa-437a-a435-781c5c8682f1	{"type": "Historical", "results": {"error": "The daemon was idle while the server had it running this scan, and never reported how the scan ended", "phase": "Failed", "reason": "DaemonDroppedSession", "site_id": "b96af724-0f9c-4409-986d-90b1c2c124ff", "progress": 0, "warnings": [], "daemon_id": "d9503856-47aa-437a-a435-781c5c8682f1", "session_id": "68690167-4bf9-40db-9756-207731c78629", "started_at": "2026-09-16T19:13:38.792500966Z", "finished_at": "2026-12-25T19:52:57.231584Z", "discovery_id": null, "daemon_version": "0.13.6", "discovery_type": {"type": "Unified", "host_id": "fe9f2b88-655a-44e9-b2b2-b89b797b34ad", "subnet_ids": null, "scan_settings": {"arp_retries": null, "arp_rate_pps": null, "is_full_scan": false, "scan_rate_pps": null, "use_npcap_arp": false, "arp_scan_cutoff": null, "full_scan_interval": null, "port_scan_batch_size": null, "max_discovery_duration": null, "probe_raw_socket_ports": false, "trust_port_only_detections": false}, "host_naming_fallback": "BestService"}, "last_update_at": "2026-12-25T19:52:56.947980Z", "hosts_discovered": null, "estimated_remaining_secs": null}}	{"type": "Unified", "host_id": "fe9f2b88-655a-44e9-b2b2-b89b797b34ad", "subnet_ids": null, "scan_settings": {"arp_retries": null, "arp_rate_pps": null, "is_full_scan": false, "scan_rate_pps": null, "use_npcap_arp": false, "arp_scan_cutoff": null, "full_scan_interval": null, "port_scan_batch_size": null, "max_discovery_duration": null, "probe_raw_socket_ports": false, "trust_port_only_detections": false}, "host_naming_fallback": "BestService"}	Discovery	2026-09-16 19:13:38.7925+00	2026-12-25 19:52:57.232603+00	0	f	[]
44f7e86f-6967-4377-8b7f-da46f44e579e	b96af724-0f9c-4409-986d-90b1c2c124ff	d9503856-47aa-437a-a435-781c5c8682f1	{"type": "Historical", "results": {"error": "The daemon was idle while the server had it running this scan, and never reported how the scan ended", "phase": "Failed", "reason": "DaemonDroppedSession", "site_id": "b96af724-0f9c-4409-986d-90b1c2c124ff", "progress": 0, "warnings": [], "daemon_id": "d9503856-47aa-437a-a435-781c5c8682f1", "session_id": "b3287603-7c63-47ac-886a-4b6bb9cb2151", "started_at": "2026-08-01T21:25:32.482042816Z", "finished_at": "2026-12-25T19:52:58.018018Z", "discovery_id": null, "daemon_version": "0.16.2", "discovery_type": {"type": "Unified", "host_id": "b9ed7c60-90f9-4aea-ba6d-089f82acd280", "subnet_ids": null, "scan_settings": {"arp_retries": null, "arp_rate_pps": null, "is_full_scan": false, "scan_rate_pps": null, "use_npcap_arp": false, "arp_scan_cutoff": null, "full_scan_interval": null, "port_scan_batch_size": null, "max_discovery_duration": null, "probe_raw_socket_ports": false, "trust_port_only_detections": false}, "host_naming_fallback": "BestService"}, "last_update_at": "2026-12-25T19:52:57.698783Z", "hosts_discovered": null, "estimated_remaining_secs": null}}	{"type": "Unified", "host_id": "b9ed7c60-90f9-4aea-ba6d-089f82acd280", "subnet_ids": null, "scan_settings": {"arp_retries": null, "arp_rate_pps": null, "is_full_scan": false, "scan_rate_pps": null, "use_npcap_arp": false, "arp_scan_cutoff": null, "full_scan_interval": null, "port_scan_batch_size": null, "max_discovery_duration": null, "probe_raw_socket_ports": false, "trust_port_only_detections": false}, "host_naming_fallback": "BestService"}	Discovery	2026-08-01 21:25:32.482042+00	2026-12-25 19:52:58.019118+00	0	f	[]
ffcc7c85-98f3-4e67-83e3-b2c65777316e	b96af724-0f9c-4409-986d-90b1c2c124ff	d9503856-47aa-437a-a435-781c5c8682f1	{"type": "Historical", "results": {"error": "The daemon was idle while the server had it running this scan, and never reported how the scan ended", "phase": "Failed", "reason": "DaemonDroppedSession", "site_id": "b96af724-0f9c-4409-986d-90b1c2c124ff", "progress": 0, "warnings": [], "daemon_id": "d9503856-47aa-437a-a435-781c5c8682f1", "session_id": "69664faf-d5dd-440a-b554-0af052ce9005", "started_at": "2026-08-01T21:20:27.123050289Z", "finished_at": "2026-12-25T19:52:58.024578Z", "discovery_id": null, "daemon_version": "0.16.2", "discovery_type": {"type": "Unified", "host_id": "b6b48830-db6a-4d8f-8c70-db5516f3e458", "subnet_ids": null, "scan_settings": {"arp_retries": null, "arp_rate_pps": null, "is_full_scan": false, "scan_rate_pps": null, "use_npcap_arp": false, "arp_scan_cutoff": null, "full_scan_interval": null, "port_scan_batch_size": null, "max_discovery_duration": null, "probe_raw_socket_ports": false, "trust_port_only_detections": false}, "host_naming_fallback": "BestService"}, "last_update_at": "2026-12-25T19:52:57.645103Z", "hosts_discovered": null, "estimated_remaining_secs": null}}	{"type": "Unified", "host_id": "b6b48830-db6a-4d8f-8c70-db5516f3e458", "subnet_ids": null, "scan_settings": {"arp_retries": null, "arp_rate_pps": null, "is_full_scan": false, "scan_rate_pps": null, "use_npcap_arp": false, "arp_scan_cutoff": null, "full_scan_interval": null, "port_scan_batch_size": null, "max_discovery_duration": null, "probe_raw_socket_ports": false, "trust_port_only_detections": false}, "host_naming_fallback": "BestService"}	Discovery	2026-08-01 21:20:27.12305+00	2026-12-25 19:52:58.02556+00	0	f	[]
fd554b16-7bf4-4486-9e19-700118f89dba	b96af724-0f9c-4409-986d-90b1c2c124ff	d9503856-47aa-437a-a435-781c5c8682f1	{"type": "Historical", "results": {"error": "The daemon was idle while the server had it running this scan, and never reported how the scan ended", "phase": "Failed", "reason": "DaemonDroppedSession", "site_id": "b96af724-0f9c-4409-986d-90b1c2c124ff", "progress": 0, "warnings": [], "daemon_id": "d9503856-47aa-437a-a435-781c5c8682f1", "session_id": "557486b8-0125-4f97-a586-fe9ae5f972d8", "started_at": "2026-09-03T18:01:02.050183807Z", "finished_at": "2026-12-25T19:52:55.823820Z", "discovery_id": null, "daemon_version": "0.17.12", "discovery_type": {"type": "Unified", "host_id": "cea1b136-864f-46f0-8684-69205c308fd2", "subnet_ids": null, "scan_settings": {"arp_retries": null, "arp_rate_pps": null, "is_full_scan": false, "scan_rate_pps": null, "use_npcap_arp": false, "arp_scan_cutoff": null, "full_scan_interval": null, "port_scan_batch_size": null, "max_discovery_duration": null, "probe_raw_socket_ports": false, "trust_port_only_detections": false}, "host_naming_fallback": "BestService"}, "last_update_at": "2026-12-25T19:52:55.531481Z", "hosts_discovered": null, "estimated_remaining_secs": null}}	{"type": "Unified", "host_id": "cea1b136-864f-46f0-8684-69205c308fd2", "subnet_ids": null, "scan_settings": {"arp_retries": null, "arp_rate_pps": null, "is_full_scan": false, "scan_rate_pps": null, "use_npcap_arp": false, "arp_scan_cutoff": null, "full_scan_interval": null, "port_scan_batch_size": null, "max_discovery_duration": null, "probe_raw_socket_ports": false, "trust_port_only_detections": false}, "host_naming_fallback": "BestService"}	Discovery	2026-09-03 18:01:02.050183+00	2026-12-25 19:52:55.824738+00	0	f	[]
c8d88fc5-1d86-4ae5-8925-53179de442c7	b96af724-0f9c-4409-986d-90b1c2c124ff	d9503856-47aa-437a-a435-781c5c8682f1	{"type": "Historical", "results": {"error": "The daemon was idle while the server had it running this scan, and never reported how the scan ended", "phase": "Failed", "reason": "DaemonDroppedSession", "site_id": "b96af724-0f9c-4409-986d-90b1c2c124ff", "progress": 0, "warnings": [], "daemon_id": "d9503856-47aa-437a-a435-781c5c8682f1", "session_id": "1811938e-d0f9-4568-bc69-ef3f2931e9ef", "started_at": "2026-08-25T01:24:07.586140654Z", "finished_at": "2026-12-25T19:52:56.498431Z", "discovery_id": null, "daemon_version": "0.18.1", "discovery_type": {"type": "Unified", "host_id": "5f0170e1-a84c-4207-b391-c13297a54d48", "subnet_ids": null, "scan_settings": {"arp_retries": null, "arp_rate_pps": null, "is_full_scan": false, "scan_rate_pps": null, "use_npcap_arp": false, "arp_scan_cutoff": null, "full_scan_interval": null, "port_scan_batch_size": null, "max_discovery_duration": null, "probe_raw_socket_ports": false, "trust_port_only_detections": false}, "host_naming_fallback": "BestService"}, "last_update_at": "2026-12-25T19:52:55.897005Z", "hosts_discovered": null, "estimated_remaining_secs": null}}	{"type": "Unified", "host_id": "5f0170e1-a84c-4207-b391-c13297a54d48", "subnet_ids": null, "scan_settings": {"arp_retries": null, "arp_rate_pps": null, "is_full_scan": false, "scan_rate_pps": null, "use_npcap_arp": false, "arp_scan_cutoff": null, "full_scan_interval": null, "port_scan_batch_size": null, "max_discovery_duration": null, "probe_raw_socket_ports": false, "trust_port_only_detections": false}, "host_naming_fallback": "BestService"}	Discovery	2026-08-25 01:24:07.58614+00	2026-12-25 19:52:56.499328+00	0	f	[]
02ca6bee-af2f-49f1-8861-5d5b5eac03a5	b96af724-0f9c-4409-986d-90b1c2c124ff	d9503856-47aa-437a-a435-781c5c8682f1	{"type": "Historical", "results": {"error": "The daemon was idle while the server had it running this scan, and never reported how the scan ended", "phase": "Failed", "reason": "DaemonDroppedSession", "site_id": "b96af724-0f9c-4409-986d-90b1c2c124ff", "progress": 0, "warnings": [], "daemon_id": "d9503856-47aa-437a-a435-781c5c8682f1", "session_id": "04ade0d1-6874-420a-a1d3-6ece53cd5f6f", "started_at": "2026-04-20T17:56:03.901696836Z", "finished_at": "2026-12-25T19:52:59.056949Z", "discovery_id": null, "daemon_version": "0.17.3", "discovery_type": {"type": "Unified", "host_id": "2551f8f8-f3cf-43d9-9d28-dd99c9468591", "subnet_ids": null, "scan_settings": {"arp_retries": null, "arp_rate_pps": null, "is_full_scan": false, "scan_rate_pps": null, "use_npcap_arp": false, "arp_scan_cutoff": null, "full_scan_interval": null, "port_scan_batch_size": null, "max_discovery_duration": null, "probe_raw_socket_ports": false, "trust_port_only_detections": false}, "host_naming_fallback": "BestService"}, "last_update_at": "2026-12-25T19:52:58.574063Z", "hosts_discovered": null, "estimated_remaining_secs": null}}	{"type": "Unified", "host_id": "2551f8f8-f3cf-43d9-9d28-dd99c9468591", "subnet_ids": null, "scan_settings": {"arp_retries": null, "arp_rate_pps": null, "is_full_scan": false, "scan_rate_pps": null, "use_npcap_arp": false, "arp_scan_cutoff": null, "full_scan_interval": null, "port_scan_batch_size": null, "max_discovery_duration": null, "probe_raw_socket_ports": false, "trust_port_only_detections": false}, "host_naming_fallback": "BestService"}	Discovery	2026-04-20 17:56:03.901696+00	2026-12-25 19:52:59.058099+00	0	f	[]
29cc0dba-d659-4cfa-804d-1cadee52b078	b96af724-0f9c-4409-986d-90b1c2c124ff	d9503856-47aa-437a-a435-781c5c8682f1	{"type": "Historical", "results": {"error": "The daemon was idle while the server had it running this scan, and never reported how the scan ended", "phase": "Failed", "reason": "DaemonDroppedSession", "site_id": "b96af724-0f9c-4409-986d-90b1c2c124ff", "progress": 0, "warnings": [], "daemon_id": "d9503856-47aa-437a-a435-781c5c8682f1", "session_id": "56d2df9f-197b-49f8-b4ac-e9d4674dca7a", "started_at": "2026-10-07T13:08:30.855227146Z", "finished_at": "2026-12-25T19:53:00.354770Z", "discovery_id": null, "daemon_version": "0.18.0", "discovery_type": {"type": "Unified", "host_id": "1be4e31e-a229-440d-b0f4-20c31ee11254", "subnet_ids": null, "scan_settings": {"arp_retries": null, "arp_rate_pps": null, "is_full_scan": false, "scan_rate_pps": null, "use_npcap_arp": false, "arp_scan_cutoff": null, "full_scan_interval": null, "port_scan_batch_size": null, "max_discovery_duration": null, "probe_raw_socket_ports": false, "trust_port_only_detections": false}, "host_naming_fallback": "BestService"}, "last_update_at": "2026-12-25T19:53:00.006800Z", "hosts_discovered": null, "estimated_remaining_secs": null}}	{"type": "Unified", "host_id": "1be4e31e-a229-440d-b0f4-20c31ee11254", "subnet_ids": null, "scan_settings": {"arp_retries": null, "arp_rate_pps": null, "is_full_scan": false, "scan_rate_pps": null, "use_npcap_arp": false, "arp_scan_cutoff": null, "full_scan_interval": null, "port_scan_batch_size": null, "max_discovery_duration": null, "probe_raw_socket_ports": false, "trust_port_only_detections": false}, "host_naming_fallback": "BestService"}	Discovery	2026-10-07 13:08:30.855227+00	2026-12-25 19:53:00.355741+00	0	f	[]
09ecd712-7fa1-4656-a794-bdbb7665af82	b96af724-0f9c-4409-986d-90b1c2c124ff	d9503856-47aa-437a-a435-781c5c8682f1	{"type": "Historical", "results": {"error": "The daemon was idle while the server had it running this scan, and never reported how the scan ended", "phase": "Failed", "reason": "DaemonDroppedSession", "site_id": "b96af724-0f9c-4409-986d-90b1c2c124ff", "progress": 0, "warnings": [], "daemon_id": "d9503856-47aa-437a-a435-781c5c8682f1", "session_id": "675b82cb-527e-4541-8702-fef2a8eb5552", "started_at": "2026-08-25T02:55:08.502675512Z", "finished_at": "2026-12-25T19:52:56.495787Z", "discovery_id": null, "daemon_version": "0.18.1", "discovery_type": {"type": "Unified", "host_id": "0d2cffae-1d39-467b-91f5-fa201d8bec32", "subnet_ids": null, "scan_settings": {"arp_retries": null, "arp_rate_pps": null, "is_full_scan": false, "scan_rate_pps": null, "use_npcap_arp": false, "arp_scan_cutoff": null, "full_scan_interval": null, "port_scan_batch_size": null, "max_discovery_duration": null, "probe_raw_socket_ports": false, "trust_port_only_detections": false}, "host_naming_fallback": "BestService"}, "last_update_at": "2026-12-25T19:52:55.892560Z", "hosts_discovered": null, "estimated_remaining_secs": null}}	{"type": "Unified", "host_id": "0d2cffae-1d39-467b-91f5-fa201d8bec32", "subnet_ids": null, "scan_settings": {"arp_retries": null, "arp_rate_pps": null, "is_full_scan": false, "scan_rate_pps": null, "use_npcap_arp": false, "arp_scan_cutoff": null, "full_scan_interval": null, "port_scan_batch_size": null, "max_discovery_duration": null, "probe_raw_socket_ports": false, "trust_port_only_detections": false}, "host_naming_fallback": "BestService"}	Discovery	2026-08-25 02:55:08.502675+00	2026-12-25 19:52:56.496696+00	0	f	[]
bb394cdd-4277-4b8f-9a69-af7670174360	b96af724-0f9c-4409-986d-90b1c2c124ff	d9503856-47aa-437a-a435-781c5c8682f1	{"type": "Historical", "results": {"error": "The daemon was idle while the server had it running this scan, and never reported how the scan ended", "phase": "Failed", "reason": "DaemonDroppedSession", "site_id": "b96af724-0f9c-4409-986d-90b1c2c124ff", "progress": 0, "warnings": [], "daemon_id": "d9503856-47aa-437a-a435-781c5c8682f1", "session_id": "466f3f06-3335-4195-94cd-7b1b85eceda4", "started_at": "2026-02-01T15:39:35.137282092Z", "finished_at": "2026-12-25T19:52:58.031181Z", "discovery_id": null, "daemon_version": "0.16.2", "discovery_type": {"type": "SelfReport", "host_id": "d6e89254-a0d6-418b-9678-e75d11712fd1"}, "last_update_at": "2026-12-25T19:52:57.252939Z", "hosts_discovered": null, "estimated_remaining_secs": null}}	{"type": "SelfReport", "host_id": "d6e89254-a0d6-418b-9678-e75d11712fd1"}	Self Report — My Site	2026-02-01 15:39:35.137282+00	2026-12-25 19:52:58.032872+00	0	f	[]
4730fd80-9d7d-4ac7-9f38-7fbc51492844	b96af724-0f9c-4409-986d-90b1c2c124ff	d9503856-47aa-437a-a435-781c5c8682f1	{"type": "Historical", "results": {"error": "The daemon was idle while the server had it running this scan, and never reported how the scan ended", "phase": "Failed", "reason": "DaemonDroppedSession", "site_id": "b96af724-0f9c-4409-986d-90b1c2c124ff", "progress": 0, "warnings": [], "daemon_id": "d9503856-47aa-437a-a435-781c5c8682f1", "session_id": "e46bbbd5-df29-425e-b933-bd8b0a332217", "started_at": "2026-03-15T19:34:41.999288315Z", "finished_at": "2026-12-25T19:53:01.487328Z", "discovery_id": null, "daemon_version": "0.17.19", "discovery_type": {"type": "SelfReport", "host_id": "67ddad71-cd34-47fe-ad5f-138fe7069c76"}, "last_update_at": "2026-12-25T19:53:01.062764Z", "hosts_discovered": null, "estimated_remaining_secs": null}}	{"type": "SelfReport", "host_id": "67ddad71-cd34-47fe-ad5f-138fe7069c76"}	Self Report — My Site	2026-03-15 19:34:41.999288+00	2026-12-25 19:53:01.489147+00	0	f	[]
9cc65dfc-efc1-4552-91d6-037b055289de	b96af724-0f9c-4409-986d-90b1c2c124ff	d9503856-47aa-437a-a435-781c5c8682f1	{"type": "Historical", "results": {"error": "The daemon was idle while the server had it running this scan, and never reported how the scan ended", "phase": "Failed", "reason": "DaemonDroppedSession", "site_id": "b96af724-0f9c-4409-986d-90b1c2c124ff", "progress": 0, "warnings": [], "daemon_id": "d9503856-47aa-437a-a435-781c5c8682f1", "session_id": "be760657-cb8b-4175-8484-00ea5633e0a3", "started_at": "2026-10-15T03:33:48.001242310Z", "finished_at": "2026-12-25T19:53:03.720057Z", "discovery_id": null, "daemon_version": "0.19.6", "discovery_type": {"type": "Unified", "host_id": "6943745c-a092-47e4-9991-74ba816a3f6a", "subnet_ids": null, "scan_settings": {"arp_retries": null, "arp_rate_pps": null, "is_full_scan": false, "scan_rate_pps": null, "use_npcap_arp": false, "arp_scan_cutoff": null, "full_scan_interval": null, "port_scan_batch_size": null, "max_discovery_duration": null, "probe_raw_socket_ports": false, "trust_port_only_detections": false}, "host_naming_fallback": "BestService"}, "last_update_at": "2026-12-25T19:53:03.371630Z", "hosts_discovered": null, "estimated_remaining_secs": null}}	{"type": "Unified", "host_id": "6943745c-a092-47e4-9991-74ba816a3f6a", "subnet_ids": null, "scan_settings": {"arp_retries": null, "arp_rate_pps": null, "is_full_scan": false, "scan_rate_pps": null, "use_npcap_arp": false, "arp_scan_cutoff": null, "full_scan_interval": null, "port_scan_batch_size": null, "max_discovery_duration": null, "probe_raw_socket_ports": false, "trust_port_only_detections": false}, "host_naming_fallback": "BestService"}	Discovery	2026-10-15 03:33:48.001242+00	2026-12-25 19:53:03.721084+00	0	f	[]
7cf2b70e-f382-4c8e-a439-0b3bbe1a9dea	b96af724-0f9c-4409-986d-90b1c2c124ff	d9503856-47aa-437a-a435-781c5c8682f1	{"type": "Historical", "results": {"error": "The daemon was idle while the server had it running this scan, and never reported how the scan ended", "phase": "Failed", "reason": "DaemonDroppedSession", "site_id": "b96af724-0f9c-4409-986d-90b1c2c124ff", "progress": 0, "warnings": [], "daemon_id": "d9503856-47aa-437a-a435-781c5c8682f1", "session_id": "20717e93-7bdb-4413-9112-9ba79c38289f", "started_at": "2026-10-03T03:59:01.064308022Z", "finished_at": "2026-12-25T19:53:07.084072Z", "discovery_id": null, "daemon_version": "0.14.2", "discovery_type": {"type": "Unified", "host_id": "8cbf3b63-69a1-4338-ad0d-29660d89568d", "subnet_ids": null, "scan_settings": {"arp_retries": null, "arp_rate_pps": null, "is_full_scan": false, "scan_rate_pps": null, "use_npcap_arp": false, "arp_scan_cutoff": null, "full_scan_interval": null, "port_scan_batch_size": null, "max_discovery_duration": null, "probe_raw_socket_ports": false, "trust_port_only_detections": false}, "host_naming_fallback": "BestService"}, "last_update_at": "2026-12-25T19:53:06.805618Z", "hosts_discovered": null, "estimated_remaining_secs": null}}	{"type": "Unified", "host_id": "8cbf3b63-69a1-4338-ad0d-29660d89568d", "subnet_ids": null, "scan_settings": {"arp_retries": null, "arp_rate_pps": null, "is_full_scan": false, "scan_rate_pps": null, "use_npcap_arp": false, "arp_scan_cutoff": null, "full_scan_interval": null, "port_scan_batch_size": null, "max_discovery_duration": null, "probe_raw_socket_ports": false, "trust_port_only_detections": false}, "host_naming_fallback": "BestService"}	Discovery	2026-10-03 03:59:01.064308+00	2026-12-25 19:53:07.084984+00	0	f	[]
fc88bb54-ff35-4fc6-b731-b931251dd884	b96af724-0f9c-4409-986d-90b1c2c124ff	d9503856-47aa-437a-a435-781c5c8682f1	{"type": "Historical", "results": {"error": "The daemon was idle while the server had it running this scan, and never reported how the scan ended", "phase": "Failed", "reason": "DaemonDroppedSession", "site_id": "b96af724-0f9c-4409-986d-90b1c2c124ff", "progress": 0, "warnings": [], "daemon_id": "d9503856-47aa-437a-a435-781c5c8682f1", "session_id": "5d98fc6a-1bba-4985-a654-bf83407df1f2", "started_at": "2026-10-14T05:48:09.745795958Z", "finished_at": "2026-12-25T19:52:56.849499Z", "discovery_id": null, "daemon_version": "0.17.16", "discovery_type": {"type": "Unified", "host_id": "469e24e9-4644-4372-ba07-8915ce6219a9", "subnet_ids": null, "scan_settings": {"arp_retries": null, "arp_rate_pps": null, "is_full_scan": false, "scan_rate_pps": null, "use_npcap_arp": false, "arp_scan_cutoff": null, "full_scan_interval": null, "port_scan_batch_size": null, "max_discovery_duration": null, "probe_raw_socket_ports": false, "trust_port_only_detections": false}, "host_naming_fallback": "BestService"}, "last_update_at": "2026-12-25T19:52:56.575592Z", "hosts_discovered": null, "estimated_remaining_secs": null}}	{"type": "Unified", "host_id": "469e24e9-4644-4372-ba07-8915ce6219a9", "subnet_ids": null, "scan_settings": {"arp_retries": null, "arp_rate_pps": null, "is_full_scan": false, "scan_rate_pps": null, "use_npcap_arp": false, "arp_scan_cutoff": null, "full_scan_interval": null, "port_scan_batch_size": null, "max_discovery_duration": null, "probe_raw_socket_ports": false, "trust_port_only_detections": false}, "host_naming_fallback": "BestService"}	Discovery	2026-10-14 05:48:09.745795+00	2026-12-25 19:52:56.850559+00	0	f	[]
f18e448b-63a2-4e68-9f95-25fac9d35a54	b96af724-0f9c-4409-986d-90b1c2c124ff	d9503856-47aa-437a-a435-781c5c8682f1	{"type": "Historical", "results": {"error": "The daemon was idle while the server had it running this scan, and never reported how the scan ended", "phase": "Failed", "reason": "DaemonDroppedSession", "site_id": "b96af724-0f9c-4409-986d-90b1c2c124ff", "progress": 0, "warnings": [], "daemon_id": "d9503856-47aa-437a-a435-781c5c8682f1", "session_id": "7e06b95e-3b67-41c4-9049-978411591e7c", "started_at": "2026-08-01T21:22:02.500665824Z", "finished_at": "2026-12-25T19:52:58.014604Z", "discovery_id": null, "daemon_version": "0.16.2", "discovery_type": {"type": "Unified", "host_id": "b9ed7c60-90f9-4aea-ba6d-089f82acd280", "subnet_ids": null, "scan_settings": {"arp_retries": null, "arp_rate_pps": null, "is_full_scan": false, "scan_rate_pps": null, "use_npcap_arp": false, "arp_scan_cutoff": null, "full_scan_interval": null, "port_scan_batch_size": null, "max_discovery_duration": null, "probe_raw_socket_ports": false, "trust_port_only_detections": false}, "host_naming_fallback": "BestService"}, "last_update_at": "2026-12-25T19:52:57.693438Z", "hosts_discovered": null, "estimated_remaining_secs": null}}	{"type": "Unified", "host_id": "b9ed7c60-90f9-4aea-ba6d-089f82acd280", "subnet_ids": null, "scan_settings": {"arp_retries": null, "arp_rate_pps": null, "is_full_scan": false, "scan_rate_pps": null, "use_npcap_arp": false, "arp_scan_cutoff": null, "full_scan_interval": null, "port_scan_batch_size": null, "max_discovery_duration": null, "probe_raw_socket_ports": false, "trust_port_only_detections": false}, "host_naming_fallback": "BestService"}	Discovery	2026-08-01 21:22:02.500665+00	2026-12-25 19:52:58.015728+00	0	f	[]
1442786f-f140-40cb-95b3-fcec7845019b	b96af724-0f9c-4409-986d-90b1c2c124ff	d9503856-47aa-437a-a435-781c5c8682f1	{"type": "Historical", "results": {"error": "The daemon was idle while the server had it running this scan, and never reported how the scan ended", "phase": "Failed", "reason": "DaemonDroppedSession", "site_id": "b96af724-0f9c-4409-986d-90b1c2c124ff", "progress": 0, "warnings": [], "daemon_id": "d9503856-47aa-437a-a435-781c5c8682f1", "session_id": "6b771cb0-0931-4c07-a677-efe6aa5bc5bd", "started_at": "2026-02-01T15:40:05.145636842Z", "finished_at": "2026-12-25T19:52:58.021097Z", "discovery_id": null, "daemon_version": "0.16.2", "discovery_type": {"type": "Network", "subnet_ids": null, "snmp_credentials": {"daemon_os": null, "ip_overrides": [], "default_credential": null, "default_credential_id": null}, "host_naming_fallback": "BestService"}, "last_update_at": "2026-12-25T19:52:57.293437Z", "hosts_discovered": null, "estimated_remaining_secs": null}}	{"type": "Network", "subnet_ids": null, "snmp_credentials": {"daemon_os": null, "ip_overrides": [], "default_credential": null, "default_credential_id": null}, "host_naming_fallback": "BestService"}	Network Discovery — My Site	2026-02-01 15:40:05.145636+00	2026-12-25 19:52:58.022797+00	0	f	[]
857f5b83-db1a-417a-acd7-6c4d3894c325	b96af724-0f9c-4409-986d-90b1c2c124ff	d9503856-47aa-437a-a435-781c5c8682f1	{"type": "Historical", "results": {"error": "The daemon was idle while the server had it running this scan, and never reported how the scan ended", "phase": "Failed", "reason": "DaemonDroppedSession", "site_id": "b96af724-0f9c-4409-986d-90b1c2c124ff", "progress": 0, "warnings": [], "daemon_id": "d9503856-47aa-437a-a435-781c5c8682f1", "session_id": "afde3201-cb3d-4b85-bb8f-470b83cba2a3", "started_at": "2026-02-01T15:48:58.546419422Z", "finished_at": "2026-12-25T19:52:58.027557Z", "discovery_id": null, "daemon_version": "0.16.2", "discovery_type": {"type": "Network", "subnet_ids": null, "snmp_credentials": {"daemon_os": null, "ip_overrides": [], "default_credential": null, "default_credential_id": null}, "host_naming_fallback": "BestService"}, "last_update_at": "2026-12-25T19:52:57.336176Z", "hosts_discovered": null, "estimated_remaining_secs": null}}	{"type": "Network", "subnet_ids": null, "snmp_credentials": {"daemon_os": null, "ip_overrides": [], "default_credential": null, "default_credential_id": null}, "host_naming_fallback": "BestService"}	Network Discovery — My Site	2026-02-01 15:48:58.546419+00	2026-12-25 19:52:58.029229+00	0	f	[]
c7e917d4-906a-4dff-9364-94726b77b26f	b96af724-0f9c-4409-986d-90b1c2c124ff	d9503856-47aa-437a-a435-781c5c8682f1	{"type": "Historical", "results": {"error": "The daemon was idle while the server had it running this scan, and never reported how the scan ended", "phase": "Failed", "reason": "DaemonDroppedSession", "site_id": "b96af724-0f9c-4409-986d-90b1c2c124ff", "progress": 0, "warnings": [], "daemon_id": "d9503856-47aa-437a-a435-781c5c8682f1", "session_id": "8dab7a99-5955-498a-b597-5e7bb0e5d62a", "started_at": "2026-04-28T19:55:22.652516977Z", "finished_at": "2026-12-25T19:52:58.547710Z", "discovery_id": null, "daemon_version": "0.16.1", "discovery_type": {"type": "Unified", "host_id": "c16a9026-e029-4161-8963-20186c87d56c", "subnet_ids": null, "scan_settings": {"arp_retries": null, "arp_rate_pps": null, "is_full_scan": false, "scan_rate_pps": null, "use_npcap_arp": false, "arp_scan_cutoff": null, "full_scan_interval": null, "port_scan_batch_size": null, "max_discovery_duration": null, "probe_raw_socket_ports": false, "trust_port_only_detections": false}, "host_naming_fallback": "BestService"}, "last_update_at": "2026-12-25T19:52:58.166609Z", "hosts_discovered": null, "estimated_remaining_secs": null}}	{"type": "Unified", "host_id": "c16a9026-e029-4161-8963-20186c87d56c", "subnet_ids": null, "scan_settings": {"arp_retries": null, "arp_rate_pps": null, "is_full_scan": false, "scan_rate_pps": null, "use_npcap_arp": false, "arp_scan_cutoff": null, "full_scan_interval": null, "port_scan_batch_size": null, "max_discovery_duration": null, "probe_raw_socket_ports": false, "trust_port_only_detections": false}, "host_naming_fallback": "BestService"}	Discovery	2026-04-28 19:55:22.652516+00	2026-12-25 19:52:58.548893+00	0	f	[]
1f9b1d0d-9f5e-4617-84dd-845ba3e86f23	b96af724-0f9c-4409-986d-90b1c2c124ff	d9503856-47aa-437a-a435-781c5c8682f1	{"type": "Historical", "results": {"error": "The daemon was idle while the server had it running this scan, and never reported how the scan ended", "phase": "Failed", "reason": "DaemonDroppedSession", "site_id": "b96af724-0f9c-4409-986d-90b1c2c124ff", "progress": 0, "warnings": [], "daemon_id": "d9503856-47aa-437a-a435-781c5c8682f1", "session_id": "833d88c3-2acf-4989-86de-466d44e47a7e", "started_at": "2026-10-14T05:44:39.739395480Z", "finished_at": "2026-12-25T19:52:56.855340Z", "discovery_id": null, "daemon_version": "0.17.16", "discovery_type": {"type": "Unified", "host_id": "469e24e9-4644-4372-ba07-8915ce6219a9", "subnet_ids": null, "scan_settings": {"arp_retries": null, "arp_rate_pps": null, "is_full_scan": false, "scan_rate_pps": null, "use_npcap_arp": false, "arp_scan_cutoff": null, "full_scan_interval": null, "port_scan_batch_size": null, "max_discovery_duration": null, "probe_raw_socket_ports": false, "trust_port_only_detections": false}, "host_naming_fallback": "BestService"}, "last_update_at": "2026-12-25T19:52:56.570783Z", "hosts_discovered": null, "estimated_remaining_secs": null}}	{"type": "Unified", "host_id": "469e24e9-4644-4372-ba07-8915ce6219a9", "subnet_ids": null, "scan_settings": {"arp_retries": null, "arp_rate_pps": null, "is_full_scan": false, "scan_rate_pps": null, "use_npcap_arp": false, "arp_scan_cutoff": null, "full_scan_interval": null, "port_scan_batch_size": null, "max_discovery_duration": null, "probe_raw_socket_ports": false, "trust_port_only_detections": false}, "host_naming_fallback": "BestService"}	Discovery	2026-10-14 05:44:39.739395+00	2026-12-25 19:52:56.85638+00	0	f	[]
b0969cfe-418d-4cbf-92cb-f98efd3accb4	b96af724-0f9c-4409-986d-90b1c2c124ff	d9503856-47aa-437a-a435-781c5c8682f1	{"type": "Historical", "results": {"error": "The daemon was idle while the server had it running this scan, and never reported how the scan ended", "phase": "Failed", "reason": "DaemonDroppedSession", "site_id": "b96af724-0f9c-4409-986d-90b1c2c124ff", "progress": 0, "warnings": [], "daemon_id": "d9503856-47aa-437a-a435-781c5c8682f1", "session_id": "d10e30a1-1b5e-4a25-abe9-566d427e3186", "started_at": "2026-03-24T03:12:35.661709995Z", "finished_at": "2026-12-25T19:52:59.994976Z", "discovery_id": null, "daemon_version": "0.17.22", "discovery_type": {"type": "Unified", "host_id": "80008868-cd5c-4f1e-92ea-0bd73728c9a6", "subnet_ids": null, "scan_settings": {"arp_retries": null, "arp_rate_pps": null, "is_full_scan": false, "scan_rate_pps": null, "use_npcap_arp": false, "arp_scan_cutoff": null, "full_scan_interval": null, "port_scan_batch_size": null, "max_discovery_duration": null, "probe_raw_socket_ports": false, "trust_port_only_detections": false}, "host_naming_fallback": "BestService"}, "last_update_at": "2026-12-25T19:52:59.571616Z", "hosts_discovered": null, "estimated_remaining_secs": null}}	{"type": "Unified", "host_id": "80008868-cd5c-4f1e-92ea-0bd73728c9a6", "subnet_ids": null, "scan_settings": {"arp_retries": null, "arp_rate_pps": null, "is_full_scan": false, "scan_rate_pps": null, "use_npcap_arp": false, "arp_scan_cutoff": null, "full_scan_interval": null, "port_scan_batch_size": null, "max_discovery_duration": null, "probe_raw_socket_ports": false, "trust_port_only_detections": false}, "host_naming_fallback": "BestService"}	Discovery	2026-03-24 03:12:35.661709+00	2026-12-25 19:52:59.995978+00	0	f	[]
187f5c18-6ba9-47f1-b8ed-05381f73440f	b96af724-0f9c-4409-986d-90b1c2c124ff	d9503856-47aa-437a-a435-781c5c8682f1	{"type": "Historical", "results": {"error": "The daemon was idle while the server had it running this scan, and never reported how the scan ended", "phase": "Failed", "reason": "DaemonDroppedSession", "site_id": "b96af724-0f9c-4409-986d-90b1c2c124ff", "progress": 0, "warnings": [], "daemon_id": "d9503856-47aa-437a-a435-781c5c8682f1", "session_id": "0400691f-2af1-4b20-bade-e50044271bfe", "started_at": "2026-10-07T13:13:08.735400435Z", "finished_at": "2026-12-25T19:53:00.357687Z", "discovery_id": null, "daemon_version": "0.18.0", "discovery_type": {"type": "Unified", "host_id": "bd485d9c-d591-4aae-a253-1eca3ff34bbb", "subnet_ids": null, "scan_settings": {"arp_retries": null, "arp_rate_pps": null, "is_full_scan": false, "scan_rate_pps": null, "use_npcap_arp": false, "arp_scan_cutoff": null, "full_scan_interval": null, "port_scan_batch_size": null, "max_discovery_duration": null, "probe_raw_socket_ports": false, "trust_port_only_detections": false}, "host_naming_fallback": "BestService"}, "last_update_at": "2026-12-25T19:53:00.072931Z", "hosts_discovered": null, "estimated_remaining_secs": null}}	{"type": "Unified", "host_id": "bd485d9c-d591-4aae-a253-1eca3ff34bbb", "subnet_ids": null, "scan_settings": {"arp_retries": null, "arp_rate_pps": null, "is_full_scan": false, "scan_rate_pps": null, "use_npcap_arp": false, "arp_scan_cutoff": null, "full_scan_interval": null, "port_scan_batch_size": null, "max_discovery_duration": null, "probe_raw_socket_ports": false, "trust_port_only_detections": false}, "host_naming_fallback": "BestService"}	Discovery	2026-10-07 13:13:08.7354+00	2026-12-25 19:53:00.358606+00	0	f	[]
869f59ea-0898-4f84-90cc-d2299855ace2	b96af724-0f9c-4409-986d-90b1c2c124ff	d9503856-47aa-437a-a435-781c5c8682f1	{"type": "Historical", "results": {"error": "The daemon was idle while the server had it running this scan, and never reported how the scan ended", "phase": "Failed", "reason": "DaemonDroppedSession", "site_id": "b96af724-0f9c-4409-986d-90b1c2c124ff", "progress": 0, "warnings": [], "daemon_id": "d9503856-47aa-437a-a435-781c5c8682f1", "session_id": "d10266ac-719b-4694-9b3f-047633c31a85", "started_at": "2026-11-21T14:07:05.230432Z", "finished_at": "2026-12-25T19:53:02.563024Z", "discovery_id": null, "daemon_version": "0.15.0", "discovery_type": {"type": "Unified", "host_id": "c5c9a173-cbe1-4142-b7fe-e89762864ee6", "subnet_ids": null, "scan_settings": {"arp_retries": null, "arp_rate_pps": null, "is_full_scan": false, "scan_rate_pps": null, "use_npcap_arp": false, "arp_scan_cutoff": null, "full_scan_interval": null, "port_scan_batch_size": null, "max_discovery_duration": null, "probe_raw_socket_ports": false, "trust_port_only_detections": false}, "host_naming_fallback": "BestService"}, "last_update_at": "2026-12-25T19:53:02.241843Z", "hosts_discovered": null, "last_activity_at": "2026-11-21T14:07:05.230Z", "estimated_remaining_secs": null}}	{"type": "Unified", "host_id": "c5c9a173-cbe1-4142-b7fe-e89762864ee6", "subnet_ids": null, "scan_settings": {"arp_retries": null, "arp_rate_pps": null, "is_full_scan": false, "scan_rate_pps": null, "use_npcap_arp": false, "arp_scan_cutoff": null, "full_scan_interval": null, "port_scan_batch_size": null, "max_discovery_duration": null, "probe_raw_socket_ports": false, "trust_port_only_detections": false}, "host_naming_fallback": "BestService"}	Discovery	2026-11-21 14:07:05.230432+00	2026-12-25 19:53:02.564161+00	0	f	[]
c6826508-ad32-4a60-b476-0714cc11c2ef	b96af724-0f9c-4409-986d-90b1c2c124ff	d9503856-47aa-437a-a435-781c5c8682f1	{"type": "Historical", "results": {"error": "The daemon was idle while the server had it running this scan, and never reported how the scan ended", "phase": "Failed", "reason": "DaemonDroppedSession", "site_id": "b96af724-0f9c-4409-986d-90b1c2c124ff", "progress": 0, "warnings": [], "daemon_id": "d9503856-47aa-437a-a435-781c5c8682f1", "session_id": "ca5b8138-b6c5-41bb-928c-59ab96c38227", "started_at": "2026-09-16T20:13:01.385050881Z", "finished_at": "2026-12-25T19:52:57.228671Z", "discovery_id": null, "daemon_version": "0.13.6", "discovery_type": {"type": "Unified", "host_id": "49271e8b-f7ca-452e-94e6-24ce7613e14e", "subnet_ids": null, "scan_settings": {"arp_retries": null, "arp_rate_pps": null, "is_full_scan": false, "scan_rate_pps": null, "use_npcap_arp": false, "arp_scan_cutoff": null, "full_scan_interval": null, "port_scan_batch_size": null, "max_discovery_duration": null, "probe_raw_socket_ports": false, "trust_port_only_detections": false}, "host_naming_fallback": "BestService"}, "last_update_at": "2026-12-25T19:52:56.938687Z", "hosts_discovered": null, "estimated_remaining_secs": null}}	{"type": "Unified", "host_id": "49271e8b-f7ca-452e-94e6-24ce7613e14e", "subnet_ids": null, "scan_settings": {"arp_retries": null, "arp_rate_pps": null, "is_full_scan": false, "scan_rate_pps": null, "use_npcap_arp": false, "arp_scan_cutoff": null, "full_scan_interval": null, "port_scan_batch_size": null, "max_discovery_duration": null, "probe_raw_socket_ports": false, "trust_port_only_detections": false}, "host_naming_fallback": "BestService"}	Discovery	2026-09-16 20:13:01.38505+00	2026-12-25 19:52:57.229641+00	0	f	[]
5a29b559-b063-4ce1-873a-3816943d2462	b96af724-0f9c-4409-986d-90b1c2c124ff	d9503856-47aa-437a-a435-781c5c8682f1	{"type": "Historical", "results": {"error": "The daemon was idle while the server had it running this scan, and never reported how the scan ended", "phase": "Failed", "reason": "DaemonDroppedSession", "site_id": "b96af724-0f9c-4409-986d-90b1c2c124ff", "progress": 0, "warnings": [], "daemon_id": "d9503856-47aa-437a-a435-781c5c8682f1", "session_id": "44164544-aa86-4db3-ad9a-503d5933df88", "started_at": "2026-09-24T21:05:01.816315928Z", "finished_at": "2026-12-25T19:53:05.534301Z", "discovery_id": null, "daemon_version": "0.20.6", "discovery_type": {"type": "Unified", "host_id": "fd55fcfc-bdcf-4039-902e-d171b34fb740", "subnet_ids": null, "scan_settings": {"arp_retries": null, "arp_rate_pps": null, "is_full_scan": false, "scan_rate_pps": null, "use_npcap_arp": false, "arp_scan_cutoff": null, "full_scan_interval": null, "port_scan_batch_size": null, "max_discovery_duration": null, "probe_raw_socket_ports": false, "trust_port_only_detections": false}, "host_naming_fallback": "BestService"}, "last_update_at": "2026-12-25T19:53:05.257027Z", "hosts_discovered": null, "estimated_remaining_secs": null}}	{"type": "Unified", "host_id": "fd55fcfc-bdcf-4039-902e-d171b34fb740", "subnet_ids": null, "scan_settings": {"arp_retries": null, "arp_rate_pps": null, "is_full_scan": false, "scan_rate_pps": null, "use_npcap_arp": false, "arp_scan_cutoff": null, "full_scan_interval": null, "port_scan_batch_size": null, "max_discovery_duration": null, "probe_raw_socket_ports": false, "trust_port_only_detections": false}, "host_naming_fallback": "BestService"}	Discovery	2026-09-24 21:05:01.816315+00	2026-12-25 19:53:05.53529+00	0	f	[]
e9bf5777-a12d-4e70-8b21-50d29f393207	b96af724-0f9c-4409-986d-90b1c2c124ff	d9503856-47aa-437a-a435-781c5c8682f1	{"type": "Historical", "results": {"error": "The daemon was idle while the server had it running this scan, and never reported how the scan ended", "phase": "Failed", "reason": "DaemonDroppedSession", "site_id": "b96af724-0f9c-4409-986d-90b1c2c124ff", "progress": 0, "warnings": [], "daemon_id": "d9503856-47aa-437a-a435-781c5c8682f1", "session_id": "64824f2d-3081-44a6-a631-23dbe65e4721", "started_at": "2026-09-16T20:11:28.193921546Z", "finished_at": "2026-12-25T19:52:57.234589Z", "discovery_id": null, "daemon_version": "0.13.6", "discovery_type": {"type": "Unified", "host_id": "505ad895-0816-4969-a72c-161ebc636002", "subnet_ids": null, "scan_settings": {"arp_retries": null, "arp_rate_pps": null, "is_full_scan": false, "scan_rate_pps": null, "use_npcap_arp": false, "arp_scan_cutoff": null, "full_scan_interval": null, "port_scan_batch_size": null, "max_discovery_duration": null, "probe_raw_socket_ports": false, "trust_port_only_detections": false}, "host_naming_fallback": "BestService"}, "last_update_at": "2026-12-25T19:52:56.874436Z", "hosts_discovered": null, "estimated_remaining_secs": null}}	{"type": "Unified", "host_id": "505ad895-0816-4969-a72c-161ebc636002", "subnet_ids": null, "scan_settings": {"arp_retries": null, "arp_rate_pps": null, "is_full_scan": false, "scan_rate_pps": null, "use_npcap_arp": false, "arp_scan_cutoff": null, "full_scan_interval": null, "port_scan_batch_size": null, "max_discovery_duration": null, "probe_raw_socket_ports": false, "trust_port_only_detections": false}, "host_naming_fallback": "BestService"}	Discovery	2026-09-16 20:11:28.193921+00	2026-12-25 19:52:57.235516+00	0	f	[]
822fb88e-f033-40d9-bbbc-347d3e18c0f9	b96af724-0f9c-4409-986d-90b1c2c124ff	d9503856-47aa-437a-a435-781c5c8682f1	{"type": "Historical", "results": {"error": "The daemon was idle while the server had it running this scan, and never reported how the scan ended", "phase": "Failed", "reason": "DaemonDroppedSession", "site_id": "b96af724-0f9c-4409-986d-90b1c2c124ff", "progress": 0, "warnings": [], "daemon_id": "d9503856-47aa-437a-a435-781c5c8682f1", "session_id": "c30ae4d6-aa01-4253-94db-acdabf3a54e4", "started_at": "2026-04-28T19:09:10.681879638Z", "finished_at": "2026-12-25T19:52:58.553984Z", "discovery_id": null, "daemon_version": "0.16.1", "discovery_type": {"type": "Unified", "host_id": "dd6f90d2-d1df-49c8-bba4-cf36f7343201", "subnet_ids": null, "scan_settings": {"arp_retries": null, "arp_rate_pps": null, "is_full_scan": false, "scan_rate_pps": null, "use_npcap_arp": false, "arp_scan_cutoff": null, "full_scan_interval": null, "port_scan_batch_size": null, "max_discovery_duration": null, "probe_raw_socket_ports": false, "trust_port_only_detections": false}, "host_naming_fallback": "BestService"}, "last_update_at": "2026-12-25T19:52:58.092516Z", "hosts_discovered": null, "estimated_remaining_secs": null}}	{"type": "Unified", "host_id": "dd6f90d2-d1df-49c8-bba4-cf36f7343201", "subnet_ids": null, "scan_settings": {"arp_retries": null, "arp_rate_pps": null, "is_full_scan": false, "scan_rate_pps": null, "use_npcap_arp": false, "arp_scan_cutoff": null, "full_scan_interval": null, "port_scan_batch_size": null, "max_discovery_duration": null, "probe_raw_socket_ports": false, "trust_port_only_detections": false}, "host_naming_fallback": "BestService"}	Discovery	2026-04-28 19:09:10.681879+00	2026-12-25 19:52:58.555079+00	0	f	[]
aaaf61f4-1352-49f7-9358-fb51ea380b2e	b96af724-0f9c-4409-986d-90b1c2c124ff	d9503856-47aa-437a-a435-781c5c8682f1	{"type": "Historical", "results": {"error": "The daemon was idle while the server had it running this scan, and never reported how the scan ended", "phase": "Failed", "reason": "DaemonDroppedSession", "site_id": "b96af724-0f9c-4409-986d-90b1c2c124ff", "progress": 0, "warnings": [], "daemon_id": "d9503856-47aa-437a-a435-781c5c8682f1", "session_id": "dae6845a-5c1c-4537-8549-2cb0bb052dd7", "started_at": "2026-04-20T18:00:40.095617293Z", "finished_at": "2026-12-25T19:52:59.063216Z", "discovery_id": null, "daemon_version": "0.17.3", "discovery_type": {"type": "Unified", "host_id": "c1107482-106c-4d18-8ee2-07081aef2afb", "subnet_ids": null, "scan_settings": {"arp_retries": null, "arp_rate_pps": null, "is_full_scan": false, "scan_rate_pps": null, "use_npcap_arp": false, "arp_scan_cutoff": null, "full_scan_interval": null, "port_scan_batch_size": null, "max_discovery_duration": null, "probe_raw_socket_ports": false, "trust_port_only_detections": false}, "host_naming_fallback": "BestService"}, "last_update_at": "2026-12-25T19:52:58.666532Z", "hosts_discovered": null, "estimated_remaining_secs": null}}	{"type": "Unified", "host_id": "c1107482-106c-4d18-8ee2-07081aef2afb", "subnet_ids": null, "scan_settings": {"arp_retries": null, "arp_rate_pps": null, "is_full_scan": false, "scan_rate_pps": null, "use_npcap_arp": false, "arp_scan_cutoff": null, "full_scan_interval": null, "port_scan_batch_size": null, "max_discovery_duration": null, "probe_raw_socket_ports": false, "trust_port_only_detections": false}, "host_naming_fallback": "BestService"}	Discovery	2026-04-20 18:00:40.095617+00	2026-12-25 19:52:59.064144+00	0	f	[]
5487fa28-b43d-43ab-b0a0-9b54670ef4e0	b96af724-0f9c-4409-986d-90b1c2c124ff	d9503856-47aa-437a-a435-781c5c8682f1	{"type": "Historical", "results": {"error": "The daemon was idle while the server had it running this scan, and never reported how the scan ended", "phase": "Failed", "reason": "DaemonDroppedSession", "site_id": "b96af724-0f9c-4409-986d-90b1c2c124ff", "progress": 0, "warnings": [], "daemon_id": "d9503856-47aa-437a-a435-781c5c8682f1", "session_id": "9e24c5ae-ab53-4e0f-93db-281f3614fd56", "started_at": "2026-10-11T23:58:36.269774581Z", "finished_at": "2026-12-25T19:53:00.706497Z", "discovery_id": null, "daemon_version": "0.20.8", "discovery_type": {"type": "Unified", "host_id": "8d1f0138-018b-4734-9af4-5f196dc2a028", "subnet_ids": null, "scan_settings": {"arp_retries": null, "arp_rate_pps": null, "is_full_scan": false, "scan_rate_pps": null, "use_npcap_arp": false, "arp_scan_cutoff": null, "full_scan_interval": null, "port_scan_batch_size": null, "max_discovery_duration": null, "probe_raw_socket_ports": false, "trust_port_only_detections": false}, "host_naming_fallback": "BestService"}, "last_update_at": "2026-12-25T19:53:00.369209Z", "hosts_discovered": null, "estimated_remaining_secs": null}}	{"type": "Unified", "host_id": "8d1f0138-018b-4734-9af4-5f196dc2a028", "subnet_ids": null, "scan_settings": {"arp_retries": null, "arp_rate_pps": null, "is_full_scan": false, "scan_rate_pps": null, "use_npcap_arp": false, "arp_scan_cutoff": null, "full_scan_interval": null, "port_scan_batch_size": null, "max_discovery_duration": null, "probe_raw_socket_ports": false, "trust_port_only_detections": false}, "host_naming_fallback": "BestService"}	Discovery	2026-10-11 23:58:36.269774+00	2026-12-25 19:53:00.707647+00	0	f	[]
443c67eb-b993-4110-96b3-87490574ca2c	b96af724-0f9c-4409-986d-90b1c2c124ff	d9503856-47aa-437a-a435-781c5c8682f1	{"type": "Historical", "results": {"error": "The daemon was idle while the server had it running this scan, and never reported how the scan ended", "phase": "Failed", "reason": "DaemonDroppedSession", "site_id": "b96af724-0f9c-4409-986d-90b1c2c124ff", "progress": 0, "warnings": [], "daemon_id": "d9503856-47aa-437a-a435-781c5c8682f1", "session_id": "128947fe-516b-47a0-897f-975edb8d4122", "started_at": "2026-04-20T17:24:17.714515792Z", "finished_at": "2026-12-25T19:52:59.060213Z", "discovery_id": null, "daemon_version": "0.17.3", "discovery_type": {"type": "Unified", "host_id": "41167b70-ef54-45fb-ac1c-df4f8be5f312", "subnet_ids": null, "scan_settings": {"arp_retries": null, "arp_rate_pps": null, "is_full_scan": false, "scan_rate_pps": null, "use_npcap_arp": false, "arp_scan_cutoff": null, "full_scan_interval": null, "port_scan_batch_size": null, "max_discovery_duration": null, "probe_raw_socket_ports": false, "trust_port_only_detections": false}, "host_naming_fallback": "BestService"}, "last_update_at": "2026-12-25T19:52:58.618809Z", "hosts_discovered": null, "estimated_remaining_secs": null}}	{"type": "Unified", "host_id": "41167b70-ef54-45fb-ac1c-df4f8be5f312", "subnet_ids": null, "scan_settings": {"arp_retries": null, "arp_rate_pps": null, "is_full_scan": false, "scan_rate_pps": null, "use_npcap_arp": false, "arp_scan_cutoff": null, "full_scan_interval": null, "port_scan_batch_size": null, "max_discovery_duration": null, "probe_raw_socket_ports": false, "trust_port_only_detections": false}, "host_naming_fallback": "BestService"}	Discovery	2026-04-20 17:24:17.714515+00	2026-12-25 19:52:59.061208+00	0	f	[]
ff249d35-7746-4784-b0ba-2f326a98db90	b96af724-0f9c-4409-986d-90b1c2c124ff	d9503856-47aa-437a-a435-781c5c8682f1	{"type": "Historical", "results": {"error": "The daemon was idle while the server had it running this scan, and never reported how the scan ended", "phase": "Failed", "reason": "DaemonDroppedSession", "site_id": "b96af724-0f9c-4409-986d-90b1c2c124ff", "progress": 0, "warnings": [], "daemon_id": "d9503856-47aa-437a-a435-781c5c8682f1", "session_id": "2fdd805f-0e91-427a-a614-e15a2a15a0f0", "started_at": "2026-07-05T00:02:02.946186416Z", "finished_at": "2026-12-25T19:52:59.552659Z", "discovery_id": null, "daemon_version": "0.15.1", "discovery_type": {"type": "Unified", "host_id": "4ad32cd4-5017-4aa6-81fb-2a624a987ac2", "subnet_ids": null, "scan_settings": {"arp_retries": null, "arp_rate_pps": null, "is_full_scan": false, "scan_rate_pps": null, "use_npcap_arp": false, "arp_scan_cutoff": null, "full_scan_interval": null, "port_scan_batch_size": null, "max_discovery_duration": null, "probe_raw_socket_ports": false, "trust_port_only_detections": false}, "host_naming_fallback": "BestService"}, "last_update_at": "2026-12-25T19:52:59.082243Z", "hosts_discovered": null, "estimated_remaining_secs": null}}	{"type": "Unified", "host_id": "4ad32cd4-5017-4aa6-81fb-2a624a987ac2", "subnet_ids": null, "scan_settings": {"arp_retries": null, "arp_rate_pps": null, "is_full_scan": false, "scan_rate_pps": null, "use_npcap_arp": false, "arp_scan_cutoff": null, "full_scan_interval": null, "port_scan_batch_size": null, "max_discovery_duration": null, "probe_raw_socket_ports": false, "trust_port_only_detections": false}, "host_naming_fallback": "BestService"}	Discovery	2026-07-05 00:02:02.946186+00	2026-12-25 19:52:59.553721+00	0	f	[]
3084c261-35f4-4fe7-a960-082fef600b9c	b96af724-0f9c-4409-986d-90b1c2c124ff	d9503856-47aa-437a-a435-781c5c8682f1	{"type": "Historical", "results": {"error": "The daemon was idle while the server had it running this scan, and never reported how the scan ended", "phase": "Failed", "reason": "DaemonDroppedSession", "site_id": "b96af724-0f9c-4409-986d-90b1c2c124ff", "progress": 0, "warnings": [], "daemon_id": "d9503856-47aa-437a-a435-781c5c8682f1", "session_id": "3cb1a541-0180-4104-8cec-4400d3816b04", "started_at": "2026-12-25T19:44:06.286213Z", "finished_at": "2026-12-25T19:53:01.043610Z", "discovery_id": null, "daemon_version": "0.14.19", "discovery_type": {"type": "Unified", "host_id": "e09082df-a63a-4359-a032-c59ced59d9f0", "subnet_ids": null, "scan_settings": {"arp_retries": null, "arp_rate_pps": null, "is_full_scan": false, "scan_rate_pps": null, "use_npcap_arp": false, "arp_scan_cutoff": null, "full_scan_interval": null, "port_scan_batch_size": null, "max_discovery_duration": null, "probe_raw_socket_ports": false, "trust_port_only_detections": false}, "host_naming_fallback": "BestService"}, "last_update_at": "2026-12-25T19:53:00.737028Z", "hosts_discovered": null, "last_activity_at": "2026-12-25T19:44:06.286Z", "estimated_remaining_secs": null}}	{"type": "Unified", "host_id": "e09082df-a63a-4359-a032-c59ced59d9f0", "subnet_ids": null, "scan_settings": {"arp_retries": null, "arp_rate_pps": null, "is_full_scan": false, "scan_rate_pps": null, "use_npcap_arp": false, "arp_scan_cutoff": null, "full_scan_interval": null, "port_scan_batch_size": null, "max_discovery_duration": null, "probe_raw_socket_ports": false, "trust_port_only_detections": false}, "host_naming_fallback": "BestService"}	Discovery	2026-12-25 19:44:06.286213+00	2026-12-25 19:53:01.044602+00	0	f	[]
e38cecea-5850-4daa-89c7-cda66309ba41	b96af724-0f9c-4409-986d-90b1c2c124ff	d9503856-47aa-437a-a435-781c5c8682f1	{"type": "Historical", "results": {"error": "The daemon was idle while the server had it running this scan, and never reported how the scan ended", "phase": "Failed", "reason": "DaemonDroppedSession", "site_id": "b96af724-0f9c-4409-986d-90b1c2c124ff", "progress": 0, "warnings": [], "daemon_id": "d9503856-47aa-437a-a435-781c5c8682f1", "session_id": "b368c96b-6dbf-4523-bcf9-fee0229c2dfb", "started_at": "2026-10-02T13:49:47.412762700Z", "finished_at": "2026-12-25T19:53:01.855848Z", "discovery_id": null, "daemon_version": "0.17.11", "discovery_type": {"type": "Unified", "host_id": "6aeae378-cd4b-493a-8bff-471792dff268", "subnet_ids": null, "scan_settings": {"arp_retries": null, "arp_rate_pps": null, "is_full_scan": false, "scan_rate_pps": null, "use_npcap_arp": false, "arp_scan_cutoff": null, "full_scan_interval": null, "port_scan_batch_size": null, "max_discovery_duration": null, "probe_raw_socket_ports": false, "trust_port_only_detections": false}, "host_naming_fallback": "BestService"}, "last_update_at": "2026-12-25T19:53:01.502368Z", "hosts_discovered": null, "estimated_remaining_secs": null}}	{"type": "Unified", "host_id": "6aeae378-cd4b-493a-8bff-471792dff268", "subnet_ids": null, "scan_settings": {"arp_retries": null, "arp_rate_pps": null, "is_full_scan": false, "scan_rate_pps": null, "use_npcap_arp": false, "arp_scan_cutoff": null, "full_scan_interval": null, "port_scan_batch_size": null, "max_discovery_duration": null, "probe_raw_socket_ports": false, "trust_port_only_detections": false}, "host_naming_fallback": "BestService"}	Discovery	2026-10-02 13:49:47.412762+00	2026-12-25 19:53:01.857036+00	0	f	[]
494f6170-544d-43e4-8fa7-9ae2023ad7c1	b96af724-0f9c-4409-986d-90b1c2c124ff	d9503856-47aa-437a-a435-781c5c8682f1	{"type": "Historical", "results": {"error": "The daemon was idle while the server had it running this scan, and never reported how the scan ended", "phase": "Failed", "reason": "DaemonDroppedSession", "site_id": "b96af724-0f9c-4409-986d-90b1c2c124ff", "progress": 0, "warnings": [], "daemon_id": "d9503856-47aa-437a-a435-781c5c8682f1", "session_id": "13aa0c04-f207-47b3-9c03-0f3209efab76", "started_at": "2026-10-12T00:03:18.358288758Z", "finished_at": "2026-12-25T19:53:00.709718Z", "discovery_id": null, "daemon_version": "0.20.8", "discovery_type": {"type": "Unified", "host_id": "a2f4c68b-164e-497e-8245-525705dbc63f", "subnet_ids": null, "scan_settings": {"arp_retries": null, "arp_rate_pps": null, "is_full_scan": false, "scan_rate_pps": null, "use_npcap_arp": false, "arp_scan_cutoff": null, "full_scan_interval": null, "port_scan_batch_size": null, "max_discovery_duration": null, "probe_raw_socket_ports": false, "trust_port_only_detections": false}, "host_naming_fallback": "BestService"}, "last_update_at": "2026-12-25T19:53:00.435700Z", "hosts_discovered": null, "estimated_remaining_secs": null}}	{"type": "Unified", "host_id": "a2f4c68b-164e-497e-8245-525705dbc63f", "subnet_ids": null, "scan_settings": {"arp_retries": null, "arp_rate_pps": null, "is_full_scan": false, "scan_rate_pps": null, "use_npcap_arp": false, "arp_scan_cutoff": null, "full_scan_interval": null, "port_scan_batch_size": null, "max_discovery_duration": null, "probe_raw_socket_ports": false, "trust_port_only_detections": false}, "host_naming_fallback": "BestService"}	Discovery	2026-10-12 00:03:18.358288+00	2026-12-25 19:53:00.710704+00	0	f	[]
f02930c0-278c-4e5a-b95f-cbd12d82fbb5	b96af724-0f9c-4409-986d-90b1c2c124ff	d9503856-47aa-437a-a435-781c5c8682f1	{"type": "Historical", "results": {"error": "The daemon was idle while the server had it running this scan, and never reported how the scan ended", "phase": "Failed", "reason": "DaemonDroppedSession", "site_id": "b96af724-0f9c-4409-986d-90b1c2c124ff", "progress": 0, "warnings": [], "daemon_id": "d9503856-47aa-437a-a435-781c5c8682f1", "session_id": "93db1812-9fa5-4c4b-a36b-d687b363811c", "started_at": "2026-10-02T13:50:58.545317669Z", "finished_at": "2026-12-25T19:53:01.859061Z", "discovery_id": null, "daemon_version": "0.17.11", "discovery_type": {"type": "Unified", "host_id": "164154f4-2a78-4cea-be86-6d4548e4765b", "subnet_ids": null, "scan_settings": {"arp_retries": null, "arp_rate_pps": null, "is_full_scan": false, "scan_rate_pps": null, "use_npcap_arp": false, "arp_scan_cutoff": null, "full_scan_interval": null, "port_scan_batch_size": null, "max_discovery_duration": null, "probe_raw_socket_ports": false, "trust_port_only_detections": false}, "host_naming_fallback": "BestService"}, "last_update_at": "2026-12-25T19:53:01.562957Z", "hosts_discovered": null, "estimated_remaining_secs": null}}	{"type": "Unified", "host_id": "164154f4-2a78-4cea-be86-6d4548e4765b", "subnet_ids": null, "scan_settings": {"arp_retries": null, "arp_rate_pps": null, "is_full_scan": false, "scan_rate_pps": null, "use_npcap_arp": false, "arp_scan_cutoff": null, "full_scan_interval": null, "port_scan_batch_size": null, "max_discovery_duration": null, "probe_raw_socket_ports": false, "trust_port_only_detections": false}, "host_naming_fallback": "BestService"}	Discovery	2026-10-02 13:50:58.545317+00	2026-12-25 19:53:01.859962+00	0	f	[]
a2f51796-526c-433a-bf31-972279f46e2e	b96af724-0f9c-4409-986d-90b1c2c124ff	d9503856-47aa-437a-a435-781c5c8682f1	{"type": "Historical", "results": {"error": "The daemon was idle while the server had it running this scan, and never reported how the scan ended", "phase": "Failed", "reason": "DaemonDroppedSession", "site_id": "b96af724-0f9c-4409-986d-90b1c2c124ff", "progress": 0, "warnings": [], "daemon_id": "d9503856-47aa-437a-a435-781c5c8682f1", "session_id": "c50795be-e20e-483e-857d-f04a9f103f60", "started_at": "2026-08-17T00:25:40.701352183Z", "finished_at": "2026-12-25T19:53:02.217728Z", "discovery_id": null, "daemon_version": "0.20.1", "discovery_type": {"type": "Unified", "host_id": "72944247-e7a7-4b25-9a55-37b0e5183ecd", "subnet_ids": null, "scan_settings": {"arp_retries": null, "arp_rate_pps": null, "is_full_scan": false, "scan_rate_pps": null, "use_npcap_arp": false, "arp_scan_cutoff": null, "full_scan_interval": null, "port_scan_batch_size": null, "max_discovery_duration": null, "probe_raw_socket_ports": false, "trust_port_only_detections": false}, "host_naming_fallback": "BestService"}, "last_update_at": "2026-12-25T19:53:01.926427Z", "hosts_discovered": null, "estimated_remaining_secs": null}}	{"type": "Unified", "host_id": "72944247-e7a7-4b25-9a55-37b0e5183ecd", "subnet_ids": null, "scan_settings": {"arp_retries": null, "arp_rate_pps": null, "is_full_scan": false, "scan_rate_pps": null, "use_npcap_arp": false, "arp_scan_cutoff": null, "full_scan_interval": null, "port_scan_batch_size": null, "max_discovery_duration": null, "probe_raw_socket_ports": false, "trust_port_only_detections": false}, "host_naming_fallback": "BestService"}	Discovery	2026-08-17 00:25:40.701352+00	2026-12-25 19:53:02.218799+00	0	f	[]
3e8b1940-1d8f-4839-a174-4dadff8bbb65	b96af724-0f9c-4409-986d-90b1c2c124ff	d9503856-47aa-437a-a435-781c5c8682f1	{"type": "Historical", "results": {"error": "The daemon was idle while the server had it running this scan, and never reported how the scan ended", "phase": "Failed", "reason": "DaemonDroppedSession", "site_id": "b96af724-0f9c-4409-986d-90b1c2c124ff", "progress": 0, "warnings": [], "daemon_id": "d9503856-47aa-437a-a435-781c5c8682f1", "session_id": "b43a3d5a-af6a-42f8-bf72-70c87206ab39", "started_at": "2026-07-22T23:04:06.688284640Z", "finished_at": "2026-12-25T19:53:03.359449Z", "discovery_id": null, "daemon_version": "0.18.2", "discovery_type": {"type": "Unified", "host_id": "ea19a9cd-5a65-4620-bff8-eb890602e187", "subnet_ids": null, "scan_settings": {"arp_retries": null, "arp_rate_pps": null, "is_full_scan": false, "scan_rate_pps": null, "use_npcap_arp": false, "arp_scan_cutoff": null, "full_scan_interval": null, "port_scan_batch_size": null, "max_discovery_duration": null, "probe_raw_socket_ports": false, "trust_port_only_detections": false}, "host_naming_fallback": "BestService"}, "last_update_at": "2026-12-25T19:53:03.069677Z", "hosts_discovered": null, "estimated_remaining_secs": null}}	{"type": "Unified", "host_id": "ea19a9cd-5a65-4620-bff8-eb890602e187", "subnet_ids": null, "scan_settings": {"arp_retries": null, "arp_rate_pps": null, "is_full_scan": false, "scan_rate_pps": null, "use_npcap_arp": false, "arp_scan_cutoff": null, "full_scan_interval": null, "port_scan_batch_size": null, "max_discovery_duration": null, "probe_raw_socket_ports": false, "trust_port_only_detections": false}, "host_naming_fallback": "BestService"}	Discovery	2026-07-22 23:04:06.688284+00	2026-12-25 19:53:03.360392+00	0	f	[]
f8eb8116-1696-43f7-9834-898cfd255abb	b96af724-0f9c-4409-986d-90b1c2c124ff	d9503856-47aa-437a-a435-781c5c8682f1	{"type": "Historical", "results": {"error": "The daemon was idle while the server had it running this scan, and never reported how the scan ended", "phase": "Failed", "reason": "DaemonDroppedSession", "site_id": "b96af724-0f9c-4409-986d-90b1c2c124ff", "progress": 0, "warnings": [], "daemon_id": "d9503856-47aa-437a-a435-781c5c8682f1", "session_id": "2453f28d-e87c-4753-80ad-0416d47c71f8", "started_at": "2026-10-11T23:59:48.356682576Z", "finished_at": "2026-12-25T19:53:00.712821Z", "discovery_id": null, "daemon_version": "0.20.8", "discovery_type": {"type": "Unified", "host_id": "a2f4c68b-164e-497e-8245-525705dbc63f", "subnet_ids": null, "scan_settings": {"arp_retries": null, "arp_rate_pps": null, "is_full_scan": false, "scan_rate_pps": null, "use_npcap_arp": false, "arp_scan_cutoff": null, "full_scan_interval": null, "port_scan_batch_size": null, "max_discovery_duration": null, "probe_raw_socket_ports": false, "trust_port_only_detections": false}, "host_naming_fallback": "BestService"}, "last_update_at": "2026-12-25T19:53:00.431122Z", "hosts_discovered": null, "estimated_remaining_secs": null}}	{"type": "Unified", "host_id": "a2f4c68b-164e-497e-8245-525705dbc63f", "subnet_ids": null, "scan_settings": {"arp_retries": null, "arp_rate_pps": null, "is_full_scan": false, "scan_rate_pps": null, "use_npcap_arp": false, "arp_scan_cutoff": null, "full_scan_interval": null, "port_scan_batch_size": null, "max_discovery_duration": null, "probe_raw_socket_ports": false, "trust_port_only_detections": false}, "host_naming_fallback": "BestService"}	Discovery	2026-10-11 23:59:48.356682+00	2026-12-25 19:53:00.713756+00	0	f	[]
c3956ad5-d83a-4a64-9a0e-83e1c1711d9a	b96af724-0f9c-4409-986d-90b1c2c124ff	d9503856-47aa-437a-a435-781c5c8682f1	{"type": "Historical", "results": {"error": "The daemon was idle while the server had it running this scan, and never reported how the scan ended", "phase": "Failed", "reason": "DaemonDroppedSession", "site_id": "b96af724-0f9c-4409-986d-90b1c2c124ff", "progress": 0, "warnings": [], "daemon_id": "d9503856-47aa-437a-a435-781c5c8682f1", "session_id": "2b8a5125-8bbc-4f50-9fd7-baad3f93a89f", "started_at": "2026-08-17T00:24:03.071614457Z", "finished_at": "2026-12-25T19:53:02.214589Z", "discovery_id": null, "daemon_version": "0.20.1", "discovery_type": {"type": "Unified", "host_id": "51d0c941-a5a3-4d6c-b3a9-5afbcaed2d3d", "subnet_ids": null, "scan_settings": {"arp_retries": null, "arp_rate_pps": null, "is_full_scan": false, "scan_rate_pps": null, "use_npcap_arp": false, "arp_scan_cutoff": null, "full_scan_interval": null, "port_scan_batch_size": null, "max_discovery_duration": null, "probe_raw_socket_ports": false, "trust_port_only_detections": false}, "host_naming_fallback": "BestService"}, "last_update_at": "2026-12-25T19:53:01.880645Z", "hosts_discovered": null, "estimated_remaining_secs": null}}	{"type": "Unified", "host_id": "51d0c941-a5a3-4d6c-b3a9-5afbcaed2d3d", "subnet_ids": null, "scan_settings": {"arp_retries": null, "arp_rate_pps": null, "is_full_scan": false, "scan_rate_pps": null, "use_npcap_arp": false, "arp_scan_cutoff": null, "full_scan_interval": null, "port_scan_batch_size": null, "max_discovery_duration": null, "probe_raw_socket_ports": false, "trust_port_only_detections": false}, "host_naming_fallback": "BestService"}	Discovery	2026-08-17 00:24:03.071614+00	2026-12-25 19:53:02.215604+00	0	f	[]
f4acb02a-8263-4aa6-8599-6d2351cb36cd	b96af724-0f9c-4409-986d-90b1c2c124ff	d9503856-47aa-437a-a435-781c5c8682f1	{"type": "Historical", "results": {"error": "The daemon was idle while the server had it running this scan, and never reported how the scan ended", "phase": "Failed", "reason": "DaemonDroppedSession", "site_id": "b96af724-0f9c-4409-986d-90b1c2c124ff", "progress": 0, "warnings": [], "daemon_id": "d9503856-47aa-437a-a435-781c5c8682f1", "session_id": "3dec6b93-d9d7-46ab-94e2-ef221564d563", "started_at": "2026-09-24T21:01:31.815231601Z", "finished_at": "2026-12-25T19:53:05.531443Z", "discovery_id": null, "daemon_version": "0.20.6", "discovery_type": {"type": "Unified", "host_id": "fd55fcfc-bdcf-4039-902e-d171b34fb740", "subnet_ids": null, "scan_settings": {"arp_retries": null, "arp_rate_pps": null, "is_full_scan": false, "scan_rate_pps": null, "use_npcap_arp": false, "arp_scan_cutoff": null, "full_scan_interval": null, "port_scan_batch_size": null, "max_discovery_duration": null, "probe_raw_socket_ports": false, "trust_port_only_detections": false}, "host_naming_fallback": "BestService"}, "last_update_at": "2026-12-25T19:53:05.252167Z", "hosts_discovered": null, "estimated_remaining_secs": null}}	{"type": "Unified", "host_id": "fd55fcfc-bdcf-4039-902e-d171b34fb740", "subnet_ids": null, "scan_settings": {"arp_retries": null, "arp_rate_pps": null, "is_full_scan": false, "scan_rate_pps": null, "use_npcap_arp": false, "arp_scan_cutoff": null, "full_scan_interval": null, "port_scan_batch_size": null, "max_discovery_duration": null, "probe_raw_socket_ports": false, "trust_port_only_detections": false}, "host_naming_fallback": "BestService"}	Discovery	2026-09-24 21:01:31.815231+00	2026-12-25 19:53:05.532413+00	0	f	[]
02399d32-7690-49b6-a55b-271ec009180f	b96af724-0f9c-4409-986d-90b1c2c124ff	d9503856-47aa-437a-a435-781c5c8682f1	{"type": "Historical", "results": {"error": "The daemon was idle while the server had it running this scan, and never reported how the scan ended", "phase": "Failed", "reason": "DaemonDroppedSession", "site_id": "b96af724-0f9c-4409-986d-90b1c2c124ff", "progress": 0, "warnings": [], "daemon_id": "d9503856-47aa-437a-a435-781c5c8682f1", "session_id": "01486396-5c85-4268-b3c8-b83da1042232", "started_at": "2026-09-15T05:42:19.268112358Z", "finished_at": "2026-12-25T19:53:06.260618Z", "discovery_id": null, "daemon_version": "0.15.3", "discovery_type": {"type": "Unified", "host_id": "07c81ee1-8335-4c3c-9ae4-9df184fe7497", "subnet_ids": null, "scan_settings": {"arp_retries": null, "arp_rate_pps": null, "is_full_scan": false, "scan_rate_pps": null, "use_npcap_arp": false, "arp_scan_cutoff": null, "full_scan_interval": null, "port_scan_batch_size": null, "max_discovery_duration": null, "probe_raw_socket_ports": false, "trust_port_only_detections": false}, "host_naming_fallback": "BestService"}, "last_update_at": "2026-12-25T19:53:05.964649Z", "hosts_discovered": null, "estimated_remaining_secs": null}}	{"type": "Unified", "host_id": "07c81ee1-8335-4c3c-9ae4-9df184fe7497", "subnet_ids": null, "scan_settings": {"arp_retries": null, "arp_rate_pps": null, "is_full_scan": false, "scan_rate_pps": null, "use_npcap_arp": false, "arp_scan_cutoff": null, "full_scan_interval": null, "port_scan_batch_size": null, "max_discovery_duration": null, "probe_raw_socket_ports": false, "trust_port_only_detections": false}, "host_naming_fallback": "BestService"}	Discovery	2026-09-15 05:42:19.268112+00	2026-12-25 19:53:06.261605+00	0	f	[]
cec0ba41-1b89-4495-b7ac-2d6e55c48d46	b96af724-0f9c-4409-986d-90b1c2c124ff	d9503856-47aa-437a-a435-781c5c8682f1	{"type": "Historical", "results": {"error": "The daemon was idle while the server had it running this scan, and never reported how the scan ended", "phase": "Failed", "reason": "DaemonDroppedSession", "site_id": "b96af724-0f9c-4409-986d-90b1c2c124ff", "progress": 0, "warnings": [], "daemon_id": "d9503856-47aa-437a-a435-781c5c8682f1", "session_id": "1e8cf04d-e26d-4e84-a90f-4a534c217faf", "started_at": "2026-10-02T13:54:28.548758981Z", "finished_at": "2026-12-25T19:53:01.861716Z", "discovery_id": null, "daemon_version": "0.17.11", "discovery_type": {"type": "Unified", "host_id": "164154f4-2a78-4cea-be86-6d4548e4765b", "subnet_ids": null, "scan_settings": {"arp_retries": null, "arp_rate_pps": null, "is_full_scan": false, "scan_rate_pps": null, "use_npcap_arp": false, "arp_scan_cutoff": null, "full_scan_interval": null, "port_scan_batch_size": null, "max_discovery_duration": null, "probe_raw_socket_ports": false, "trust_port_only_detections": false}, "host_naming_fallback": "BestService"}, "last_update_at": "2026-12-25T19:53:01.567560Z", "hosts_discovered": null, "estimated_remaining_secs": null}}	{"type": "Unified", "host_id": "164154f4-2a78-4cea-be86-6d4548e4765b", "subnet_ids": null, "scan_settings": {"arp_retries": null, "arp_rate_pps": null, "is_full_scan": false, "scan_rate_pps": null, "use_npcap_arp": false, "arp_scan_cutoff": null, "full_scan_interval": null, "port_scan_batch_size": null, "max_discovery_duration": null, "probe_raw_socket_ports": false, "trust_port_only_detections": false}, "host_naming_fallback": "BestService"}	Discovery	2026-10-02 13:54:28.548758+00	2026-12-25 19:53:01.862653+00	0	f	[]
6dc2e695-3e92-49ea-8076-161a7c811a65	b96af724-0f9c-4409-986d-90b1c2c124ff	d9503856-47aa-437a-a435-781c5c8682f1	{"type": "Historical", "results": {"error": "The daemon was idle while the server had it running this scan, and never reported how the scan ended", "phase": "Failed", "reason": "DaemonDroppedSession", "site_id": "b96af724-0f9c-4409-986d-90b1c2c124ff", "progress": 0, "warnings": [], "daemon_id": "d9503856-47aa-437a-a435-781c5c8682f1", "session_id": "5b0398fc-9f3c-49b8-b244-13088ef8b70f", "started_at": "2026-12-10T00:57:32.349096Z", "finished_at": "2026-12-25T19:53:04.741602Z", "discovery_id": null, "daemon_version": "0.14.17", "discovery_type": {"type": "Unified", "host_id": "1cba2aad-3a28-4e9c-b8db-bec9bfaa09a9", "subnet_ids": null, "scan_settings": {"arp_retries": null, "arp_rate_pps": null, "is_full_scan": false, "scan_rate_pps": null, "use_npcap_arp": false, "arp_scan_cutoff": null, "full_scan_interval": null, "port_scan_batch_size": null, "max_discovery_duration": null, "probe_raw_socket_ports": false, "trust_port_only_detections": false}, "host_naming_fallback": "BestService"}, "last_update_at": "2026-12-25T19:53:04.091619Z", "hosts_discovered": null, "last_activity_at": "2026-12-10T00:57:32.349Z", "estimated_remaining_secs": null}}	{"type": "Unified", "host_id": "1cba2aad-3a28-4e9c-b8db-bec9bfaa09a9", "subnet_ids": null, "scan_settings": {"arp_retries": null, "arp_rate_pps": null, "is_full_scan": false, "scan_rate_pps": null, "use_npcap_arp": false, "arp_scan_cutoff": null, "full_scan_interval": null, "port_scan_batch_size": null, "max_discovery_duration": null, "probe_raw_socket_ports": false, "trust_port_only_detections": false}, "host_naming_fallback": "BestService"}	Discovery	2026-12-10 00:57:32.349096+00	2026-12-25 19:53:04.742582+00	0	f	[]
2dc7a18d-bdf3-4674-83d6-8e4a39fa0a4c	b96af724-0f9c-4409-986d-90b1c2c124ff	d9503856-47aa-437a-a435-781c5c8682f1	{"type": "Historical", "results": {"error": "The daemon was idle while the server had it running this scan, and never reported how the scan ended", "phase": "Failed", "reason": "DaemonDroppedSession", "site_id": "b96af724-0f9c-4409-986d-90b1c2c124ff", "progress": 0, "warnings": [], "daemon_id": "d9503856-47aa-437a-a435-781c5c8682f1", "session_id": "42d8b7a7-6a5c-409b-b8c2-d33c0af1e9c0", "started_at": "2026-08-17T00:29:10.692540259Z", "finished_at": "2026-12-25T19:53:02.211178Z", "discovery_id": null, "daemon_version": "0.20.1", "discovery_type": {"type": "Unified", "host_id": "72944247-e7a7-4b25-9a55-37b0e5183ecd", "subnet_ids": null, "scan_settings": {"arp_retries": null, "arp_rate_pps": null, "is_full_scan": false, "scan_rate_pps": null, "use_npcap_arp": false, "arp_scan_cutoff": null, "full_scan_interval": null, "port_scan_batch_size": null, "max_discovery_duration": null, "probe_raw_socket_ports": false, "trust_port_only_detections": false}, "host_naming_fallback": "BestService"}, "last_update_at": "2026-12-25T19:53:01.931129Z", "hosts_discovered": null, "estimated_remaining_secs": null}}	{"type": "Unified", "host_id": "72944247-e7a7-4b25-9a55-37b0e5183ecd", "subnet_ids": null, "scan_settings": {"arp_retries": null, "arp_rate_pps": null, "is_full_scan": false, "scan_rate_pps": null, "use_npcap_arp": false, "arp_scan_cutoff": null, "full_scan_interval": null, "port_scan_batch_size": null, "max_discovery_duration": null, "probe_raw_socket_ports": false, "trust_port_only_detections": false}, "host_naming_fallback": "BestService"}	Discovery	2026-08-17 00:29:10.69254+00	2026-12-25 19:53:02.212291+00	0	f	[]
2a0eb4e4-2107-4c6f-b56f-b3af279e8ac7	b96af724-0f9c-4409-986d-90b1c2c124ff	d9503856-47aa-437a-a435-781c5c8682f1	{"type": "Historical", "results": {"error": "The daemon was idle while the server had it running this scan, and never reported how the scan ended", "phase": "Failed", "reason": "DaemonDroppedSession", "site_id": "b96af724-0f9c-4409-986d-90b1c2c124ff", "progress": 0, "warnings": [], "daemon_id": "d9503856-47aa-437a-a435-781c5c8682f1", "session_id": "f071713f-3367-4111-8f7b-7b7b50d33aa9", "started_at": "2026-03-23T23:57:20.088532334Z", "finished_at": "2026-12-25T19:53:03.008927Z", "discovery_id": null, "daemon_version": "0.17.5", "discovery_type": {"type": "Unified", "host_id": "14fcf158-caea-47c9-82ad-38dcc2907791", "subnet_ids": null, "scan_settings": {"arp_retries": null, "arp_rate_pps": null, "is_full_scan": false, "scan_rate_pps": null, "use_npcap_arp": false, "arp_scan_cutoff": null, "full_scan_interval": null, "port_scan_batch_size": null, "max_discovery_duration": null, "probe_raw_socket_ports": false, "trust_port_only_detections": false}, "host_naming_fallback": "BestService"}, "last_update_at": "2026-12-25T19:53:02.583041Z", "hosts_discovered": null, "estimated_remaining_secs": null}}	{"type": "Unified", "host_id": "14fcf158-caea-47c9-82ad-38dcc2907791", "subnet_ids": null, "scan_settings": {"arp_retries": null, "arp_rate_pps": null, "is_full_scan": false, "scan_rate_pps": null, "use_npcap_arp": false, "arp_scan_cutoff": null, "full_scan_interval": null, "port_scan_batch_size": null, "max_discovery_duration": null, "probe_raw_socket_ports": false, "trust_port_only_detections": false}, "host_naming_fallback": "BestService"}	Discovery	2026-03-23 23:57:20.088532+00	2026-12-25 19:53:03.010013+00	0	f	[]
d4e32a8a-a9f4-4d71-8f01-fb651cb32d71	b96af724-0f9c-4409-986d-90b1c2c124ff	d9503856-47aa-437a-a435-781c5c8682f1	{"type": "Historical", "results": {"error": "The daemon was idle while the server had it running this scan, and never reported how the scan ended", "phase": "Failed", "reason": "DaemonDroppedSession", "site_id": "b96af724-0f9c-4409-986d-90b1c2c124ff", "progress": 0, "warnings": [], "daemon_id": "d9503856-47aa-437a-a435-781c5c8682f1", "session_id": "9c3d4777-a8a7-40f4-9070-c83a719cd6b6", "started_at": "2026-07-23T13:33:48.918734857Z", "finished_at": "2026-12-25T19:53:03.353500Z", "discovery_id": null, "daemon_version": "0.18.2", "discovery_type": {"type": "Unified", "host_id": "95fbda32-d081-4ef7-86c5-ac175f9995b6", "subnet_ids": null, "scan_settings": {"arp_retries": null, "arp_rate_pps": null, "is_full_scan": false, "scan_rate_pps": null, "use_npcap_arp": false, "arp_scan_cutoff": null, "full_scan_interval": null, "port_scan_batch_size": null, "max_discovery_duration": null, "probe_raw_socket_ports": false, "trust_port_only_detections": false}, "host_naming_fallback": "BestService"}, "last_update_at": "2026-12-25T19:53:03.064901Z", "hosts_discovered": null, "estimated_remaining_secs": null}}	{"type": "Unified", "host_id": "95fbda32-d081-4ef7-86c5-ac175f9995b6", "subnet_ids": null, "scan_settings": {"arp_retries": null, "arp_rate_pps": null, "is_full_scan": false, "scan_rate_pps": null, "use_npcap_arp": false, "arp_scan_cutoff": null, "full_scan_interval": null, "port_scan_batch_size": null, "max_discovery_duration": null, "probe_raw_socket_ports": false, "trust_port_only_detections": false}, "host_naming_fallback": "BestService"}	Discovery	2026-07-23 13:33:48.918734+00	2026-12-25 19:53:03.354532+00	0	f	[]
cf56bc79-b3aa-4353-9b8b-bbf7eed99e75	b96af724-0f9c-4409-986d-90b1c2c124ff	d9503856-47aa-437a-a435-781c5c8682f1	{"type": "Historical", "results": {"error": "The daemon was idle while the server had it running this scan, and never reported how the scan ended", "phase": "Failed", "reason": "DaemonDroppedSession", "site_id": "b96af724-0f9c-4409-986d-90b1c2c124ff", "progress": 0, "warnings": [], "daemon_id": "d9503856-47aa-437a-a435-781c5c8682f1", "session_id": "a8a4a82b-01b9-4d9b-9bf2-cc44f54ff1d3", "started_at": "2026-10-03T03:54:08.695159586Z", "finished_at": "2026-12-25T19:53:07.080985Z", "discovery_id": null, "daemon_version": "0.14.2", "discovery_type": {"type": "Unified", "host_id": "0e0131ba-ba9b-4828-813f-4a8c181f5836", "subnet_ids": null, "scan_settings": {"arp_retries": null, "arp_rate_pps": null, "is_full_scan": false, "scan_rate_pps": null, "use_npcap_arp": false, "arp_scan_cutoff": null, "full_scan_interval": null, "port_scan_batch_size": null, "max_discovery_duration": null, "probe_raw_socket_ports": false, "trust_port_only_detections": false}, "host_naming_fallback": "BestService"}, "last_update_at": "2026-12-25T19:53:06.728202Z", "hosts_discovered": null, "estimated_remaining_secs": null}}	{"type": "Unified", "host_id": "0e0131ba-ba9b-4828-813f-4a8c181f5836", "subnet_ids": null, "scan_settings": {"arp_retries": null, "arp_rate_pps": null, "is_full_scan": false, "scan_rate_pps": null, "use_npcap_arp": false, "arp_scan_cutoff": null, "full_scan_interval": null, "port_scan_batch_size": null, "max_discovery_duration": null, "probe_raw_socket_ports": false, "trust_port_only_detections": false}, "host_naming_fallback": "BestService"}	Discovery	2026-10-03 03:54:08.695159+00	2026-12-25 19:53:07.081952+00	0	f	[]
a5e25b56-181d-46ef-8b57-d752b6fb2564	b96af724-0f9c-4409-986d-90b1c2c124ff	d9503856-47aa-437a-a435-781c5c8682f1	{"type": "Historical", "results": {"error": "The daemon was idle while the server had it running this scan, and never reported how the scan ended", "phase": "Failed", "reason": "DaemonDroppedSession", "site_id": "b96af724-0f9c-4409-986d-90b1c2c124ff", "progress": 0, "warnings": [], "daemon_id": "d9503856-47aa-437a-a435-781c5c8682f1", "session_id": "d033c5f0-e137-4b0a-b42e-78daa430f113", "started_at": "2026-07-23T13:32:18.163549314Z", "finished_at": "2026-12-25T19:53:03.356508Z", "discovery_id": null, "daemon_version": "0.18.2", "discovery_type": {"type": "Unified", "host_id": "c37e16d2-78cb-4ad7-bffc-f8eaec8ac967", "subnet_ids": null, "scan_settings": {"arp_retries": null, "arp_rate_pps": null, "is_full_scan": false, "scan_rate_pps": null, "use_npcap_arp": false, "arp_scan_cutoff": null, "full_scan_interval": null, "port_scan_batch_size": null, "max_discovery_duration": null, "probe_raw_socket_ports": false, "trust_port_only_detections": false}, "host_naming_fallback": "BestService"}, "last_update_at": "2026-12-25T19:53:03.027754Z", "hosts_discovered": null, "estimated_remaining_secs": null}}	{"type": "Unified", "host_id": "c37e16d2-78cb-4ad7-bffc-f8eaec8ac967", "subnet_ids": null, "scan_settings": {"arp_retries": null, "arp_rate_pps": null, "is_full_scan": false, "scan_rate_pps": null, "use_npcap_arp": false, "arp_scan_cutoff": null, "full_scan_interval": null, "port_scan_batch_size": null, "max_discovery_duration": null, "probe_raw_socket_ports": false, "trust_port_only_detections": false}, "host_naming_fallback": "BestService"}	Discovery	2026-07-23 13:32:18.163549+00	2026-12-25 19:53:03.357531+00	0	f	[]
34f87a39-2cd8-4397-ab13-ffe841322b71	b96af724-0f9c-4409-986d-90b1c2c124ff	d9503856-47aa-437a-a435-781c5c8682f1	{"type": "Historical", "results": {"error": "The daemon was idle while the server had it running this scan, and never reported how the scan ended", "phase": "Failed", "reason": "DaemonDroppedSession", "site_id": "b96af724-0f9c-4409-986d-90b1c2c124ff", "progress": 0, "warnings": [], "daemon_id": "d9503856-47aa-437a-a435-781c5c8682f1", "session_id": "271037a5-7bfa-49d0-bff8-3879ffaa6d30", "started_at": "2026-11-04T16:49:09.224254Z", "finished_at": "2026-12-25T19:53:04.067442Z", "discovery_id": null, "daemon_version": "0.20.4", "discovery_type": {"type": "Unified", "host_id": "f35cae23-aec3-4e90-8c72-278e1d887c57", "subnet_ids": null, "scan_settings": {"arp_retries": null, "arp_rate_pps": null, "is_full_scan": false, "scan_rate_pps": null, "use_npcap_arp": false, "arp_scan_cutoff": null, "full_scan_interval": null, "port_scan_batch_size": null, "max_discovery_duration": null, "probe_raw_socket_ports": false, "trust_port_only_detections": false}, "host_naming_fallback": "BestService"}, "last_update_at": "2026-12-25T19:53:03.737986Z", "hosts_discovered": null, "estimated_remaining_secs": null}}	{"type": "Unified", "host_id": "f35cae23-aec3-4e90-8c72-278e1d887c57", "subnet_ids": null, "scan_settings": {"arp_retries": null, "arp_rate_pps": null, "is_full_scan": false, "scan_rate_pps": null, "use_npcap_arp": false, "arp_scan_cutoff": null, "full_scan_interval": null, "port_scan_batch_size": null, "max_discovery_duration": null, "probe_raw_socket_ports": false, "trust_port_only_detections": false}, "host_naming_fallback": "BestService"}	Discovery	2026-11-04 16:49:09.224254+00	2026-12-25 19:53:04.068605+00	0	f	[]
0c8474f7-37ec-4d4d-9674-707d7fa5207a	b96af724-0f9c-4409-986d-90b1c2c124ff	d9503856-47aa-437a-a435-781c5c8682f1	{"type": "Historical", "results": {"error": "The daemon was idle while the server had it running this scan, and never reported how the scan ended", "phase": "Failed", "reason": "DaemonDroppedSession", "site_id": "b96af724-0f9c-4409-986d-90b1c2c124ff", "progress": 0, "warnings": [], "daemon_id": "d9503856-47aa-437a-a435-781c5c8682f1", "session_id": "7612c47a-db41-4c37-8d16-fbf4ace0e41e", "started_at": "2026-01-23T03:55:10.336667754Z", "finished_at": "2026-12-25T19:53:04.737625Z", "discovery_id": null, "daemon_version": "0.14.17", "discovery_type": {"type": "Network", "subnet_ids": null, "snmp_credentials": {"daemon_os": null, "ip_overrides": [], "default_credential": null, "default_credential_id": null}, "host_naming_fallback": "BestService"}, "last_update_at": "2026-12-25T19:53:04.464158Z", "hosts_discovered": null, "estimated_remaining_secs": null}}	{"type": "Network", "subnet_ids": null, "snmp_credentials": {"daemon_os": null, "ip_overrides": [], "default_credential": null, "default_credential_id": null}, "host_naming_fallback": "BestService"}	Network Discovery — My Site	2026-01-23 03:55:10.336667+00	2026-12-25 19:53:04.739539+00	0	f	[]
fc967f78-1aae-4d02-902f-0dff438c36e1	b96af724-0f9c-4409-986d-90b1c2c124ff	d9503856-47aa-437a-a435-781c5c8682f1	{"type": "Historical", "results": {"error": "The daemon was idle while the server had it running this scan, and never reported how the scan ended", "phase": "Failed", "reason": "DaemonDroppedSession", "site_id": "b96af724-0f9c-4409-986d-90b1c2c124ff", "progress": 0, "warnings": [], "daemon_id": "d9503856-47aa-437a-a435-781c5c8682f1", "session_id": "d03e3468-38c8-46e6-bd30-43693e9db1d7", "started_at": "2026-03-09T05:16:11.595722227Z", "finished_at": "2026-12-25T19:53:05.175108Z", "discovery_id": null, "daemon_version": "0.17.17", "discovery_type": {"type": "SelfReport", "host_id": "3ef5ad9b-872d-4fc7-8f8f-e5c0186d1841"}, "last_update_at": "2026-12-25T19:53:04.760573Z", "hosts_discovered": null, "estimated_remaining_secs": null}}	{"type": "SelfReport", "host_id": "3ef5ad9b-872d-4fc7-8f8f-e5c0186d1841"}	Self Report — My Site	2026-03-09 05:16:11.595722+00	2026-12-25 19:53:05.17693+00	0	f	[]
4f786ae0-87fc-4a44-8714-855f10ea6d29	b96af724-0f9c-4409-986d-90b1c2c124ff	d9503856-47aa-437a-a435-781c5c8682f1	{"type": "Historical", "results": {"error": "The daemon was idle while the server had it running this scan, and never reported how the scan ended", "phase": "Failed", "reason": "DaemonDroppedSession", "site_id": "b96af724-0f9c-4409-986d-90b1c2c124ff", "progress": 0, "warnings": [], "daemon_id": "d9503856-47aa-437a-a435-781c5c8682f1", "session_id": "c063e961-df38-4fbb-b437-0e6e25593003", "started_at": "2026-09-24T21:00:16.922463583Z", "finished_at": "2026-12-25T19:53:05.528294Z", "discovery_id": null, "daemon_version": "0.20.6", "discovery_type": {"type": "Unified", "host_id": "ad3c2bd6-9bf9-4c4d-8534-3689c0e013c3", "subnet_ids": null, "scan_settings": {"arp_retries": null, "arp_rate_pps": null, "is_full_scan": false, "scan_rate_pps": null, "use_npcap_arp": false, "arp_scan_cutoff": null, "full_scan_interval": null, "port_scan_batch_size": null, "max_discovery_duration": null, "probe_raw_socket_ports": false, "trust_port_only_detections": false}, "host_naming_fallback": "BestService"}, "last_update_at": "2026-12-25T19:53:05.190660Z", "hosts_discovered": null, "estimated_remaining_secs": null}}	{"type": "Unified", "host_id": "ad3c2bd6-9bf9-4c4d-8534-3689c0e013c3", "subnet_ids": null, "scan_settings": {"arp_retries": null, "arp_rate_pps": null, "is_full_scan": false, "scan_rate_pps": null, "use_npcap_arp": false, "arp_scan_cutoff": null, "full_scan_interval": null, "port_scan_batch_size": null, "max_discovery_duration": null, "probe_raw_socket_ports": false, "trust_port_only_detections": false}, "host_naming_fallback": "BestService"}	Discovery	2026-09-24 21:00:16.922463+00	2026-12-25 19:53:05.52945+00	0	f	[]
887d1938-2826-4cc8-86a9-35f1fb3b6dfd	b96af724-0f9c-4409-986d-90b1c2c124ff	d9503856-47aa-437a-a435-781c5c8682f1	{"type": "Historical", "results": {"error": "The daemon was idle while the server had it running this scan, and never reported how the scan ended", "phase": "Failed", "reason": "DaemonDroppedSession", "site_id": "b96af724-0f9c-4409-986d-90b1c2c124ff", "progress": 0, "warnings": [], "daemon_id": "d9503856-47aa-437a-a435-781c5c8682f1", "session_id": "ae2ef896-c9ee-4c7d-92d0-2e940d717f51", "started_at": "2026-10-15T03:35:10.733740412Z", "finished_at": "2026-12-25T19:53:03.723154Z", "discovery_id": null, "daemon_version": "0.19.6", "discovery_type": {"type": "Unified", "host_id": "71257747-2cda-461d-be2e-37ddacd1f60c", "subnet_ids": null, "scan_settings": {"arp_retries": null, "arp_rate_pps": null, "is_full_scan": false, "scan_rate_pps": null, "use_npcap_arp": false, "arp_scan_cutoff": null, "full_scan_interval": null, "port_scan_batch_size": null, "max_discovery_duration": null, "probe_raw_socket_ports": false, "trust_port_only_detections": false}, "host_naming_fallback": "BestService"}, "last_update_at": "2026-12-25T19:53:03.434745Z", "hosts_discovered": null, "estimated_remaining_secs": null}}	{"type": "Unified", "host_id": "71257747-2cda-461d-be2e-37ddacd1f60c", "subnet_ids": null, "scan_settings": {"arp_retries": null, "arp_rate_pps": null, "is_full_scan": false, "scan_rate_pps": null, "use_npcap_arp": false, "arp_scan_cutoff": null, "full_scan_interval": null, "port_scan_batch_size": null, "max_discovery_duration": null, "probe_raw_socket_ports": false, "trust_port_only_detections": false}, "host_naming_fallback": "BestService"}	Discovery	2026-10-15 03:35:10.73374+00	2026-12-25 19:53:03.724176+00	0	f	[]
9c096f7d-bd06-41fa-a8b5-3ff30592bb4b	b96af724-0f9c-4409-986d-90b1c2c124ff	d9503856-47aa-437a-a435-781c5c8682f1	{"type": "Historical", "results": {"error": "The daemon was idle while the server had it running this scan, and never reported how the scan ended", "phase": "Failed", "reason": "DaemonDroppedSession", "site_id": "b96af724-0f9c-4409-986d-90b1c2c124ff", "progress": 0, "warnings": [], "daemon_id": "d9503856-47aa-437a-a435-781c5c8682f1", "session_id": "6778357a-eecd-47f6-bea2-ed7f57bec456", "started_at": "2026-12-21T05:46:32.538402Z", "finished_at": "2026-12-25T19:53:05.882025Z", "discovery_id": null, "daemon_version": "0.17.15", "discovery_type": {"type": "Unified", "host_id": "c030aea2-5c40-4164-bfbc-97076e262528", "subnet_ids": null, "scan_settings": {"arp_retries": null, "arp_rate_pps": null, "is_full_scan": false, "scan_rate_pps": null, "use_npcap_arp": false, "arp_scan_cutoff": null, "full_scan_interval": null, "port_scan_batch_size": null, "max_discovery_duration": null, "probe_raw_socket_ports": false, "trust_port_only_detections": false}, "host_naming_fallback": "BestService"}, "last_update_at": "2026-12-25T19:53:05.557956Z", "hosts_discovered": null, "last_activity_at": "2026-12-21T05:46:32.538Z", "estimated_remaining_secs": null}}	{"type": "Unified", "host_id": "c030aea2-5c40-4164-bfbc-97076e262528", "subnet_ids": null, "scan_settings": {"arp_retries": null, "arp_rate_pps": null, "is_full_scan": false, "scan_rate_pps": null, "use_npcap_arp": false, "arp_scan_cutoff": null, "full_scan_interval": null, "port_scan_batch_size": null, "max_discovery_duration": null, "probe_raw_socket_ports": false, "trust_port_only_detections": false}, "host_naming_fallback": "BestService"}	Discovery	2026-12-21 05:46:32.538402+00	2026-12-25 19:53:05.883018+00	0	f	[]
b691efec-a28b-4231-b5ae-9350ed8c1289	b96af724-0f9c-4409-986d-90b1c2c124ff	d9503856-47aa-437a-a435-781c5c8682f1	{"type": "Historical", "results": {"error": "The daemon was idle while the server had it running this scan, and never reported how the scan ended", "phase": "Failed", "reason": "DaemonDroppedSession", "site_id": "b96af724-0f9c-4409-986d-90b1c2c124ff", "progress": 0, "warnings": [], "daemon_id": "d9503856-47aa-437a-a435-781c5c8682f1", "session_id": "26c0ac92-5d7b-41b7-969c-9e07d17bd1be", "started_at": "2026-10-15T03:38:40.733230767Z", "finished_at": "2026-12-25T19:53:03.726029Z", "discovery_id": null, "daemon_version": "0.19.6", "discovery_type": {"type": "Unified", "host_id": "71257747-2cda-461d-be2e-37ddacd1f60c", "subnet_ids": null, "scan_settings": {"arp_retries": null, "arp_rate_pps": null, "is_full_scan": false, "scan_rate_pps": null, "use_npcap_arp": false, "arp_scan_cutoff": null, "full_scan_interval": null, "port_scan_batch_size": null, "max_discovery_duration": null, "probe_raw_socket_ports": false, "trust_port_only_detections": false}, "host_naming_fallback": "BestService"}, "last_update_at": "2026-12-25T19:53:03.439391Z", "hosts_discovered": null, "estimated_remaining_secs": null}}	{"type": "Unified", "host_id": "71257747-2cda-461d-be2e-37ddacd1f60c", "subnet_ids": null, "scan_settings": {"arp_retries": null, "arp_rate_pps": null, "is_full_scan": false, "scan_rate_pps": null, "use_npcap_arp": false, "arp_scan_cutoff": null, "full_scan_interval": null, "port_scan_batch_size": null, "max_discovery_duration": null, "probe_raw_socket_ports": false, "trust_port_only_detections": false}, "host_naming_fallback": "BestService"}	Discovery	2026-10-15 03:38:40.73323+00	2026-12-25 19:53:03.726962+00	0	f	[]
4584103d-68f5-4d9a-b467-a469bba3e95b	b96af724-0f9c-4409-986d-90b1c2c124ff	d9503856-47aa-437a-a435-781c5c8682f1	{"type": "Historical", "results": {"error": "The daemon was idle while the server had it running this scan, and never reported how the scan ended", "phase": "Failed", "reason": "DaemonDroppedSession", "site_id": "b96af724-0f9c-4409-986d-90b1c2c124ff", "progress": 0, "warnings": [], "daemon_id": "d9503856-47aa-437a-a435-781c5c8682f1", "session_id": "ed48cfed-4a98-4473-9c83-33781243c790", "started_at": "2026-03-09T05:16:41.592520993Z", "finished_at": "2026-12-25T19:53:05.177901Z", "discovery_id": null, "daemon_version": "0.17.17", "discovery_type": {"type": "Network", "subnet_ids": null, "snmp_credentials": {"daemon_os": null, "ip_overrides": [], "default_credential": null, "default_credential_id": null}, "host_naming_fallback": "BestService"}, "last_update_at": "2026-12-25T19:53:04.801330Z", "hosts_discovered": null, "estimated_remaining_secs": null}}	{"type": "Network", "subnet_ids": null, "snmp_credentials": {"daemon_os": null, "ip_overrides": [], "default_credential": null, "default_credential_id": null}, "host_naming_fallback": "BestService"}	Network Discovery — My Site	2026-03-09 05:16:41.59252+00	2026-12-25 19:53:05.179639+00	0	f	[]
f02bbfcf-f688-4d38-af2b-901cb7d584ac	b96af724-0f9c-4409-986d-90b1c2c124ff	d9503856-47aa-437a-a435-781c5c8682f1	{"type": "Historical", "results": {"error": "The daemon was idle while the server had it running this scan, and never reported how the scan ended", "phase": "Failed", "reason": "DaemonDroppedSession", "site_id": "b96af724-0f9c-4409-986d-90b1c2c124ff", "progress": 0, "warnings": [], "daemon_id": "d9503856-47aa-437a-a435-781c5c8682f1", "session_id": "289721de-ae03-40cd-95d5-6af379282969", "started_at": "2026-09-15T05:37:18.553708846Z", "finished_at": "2026-12-25T19:53:06.263502Z", "discovery_id": null, "daemon_version": "0.15.3", "discovery_type": {"type": "Unified", "host_id": "2a9b1a5e-51d9-4f13-b6e4-0b1e3e27e0dc", "subnet_ids": null, "scan_settings": {"arp_retries": null, "arp_rate_pps": null, "is_full_scan": false, "scan_rate_pps": null, "use_npcap_arp": false, "arp_scan_cutoff": null, "full_scan_interval": null, "port_scan_batch_size": null, "max_discovery_duration": null, "probe_raw_socket_ports": false, "trust_port_only_detections": false}, "host_naming_fallback": "BestService"}, "last_update_at": "2026-12-25T19:53:05.901323Z", "hosts_discovered": null, "estimated_remaining_secs": null}}	{"type": "Unified", "host_id": "2a9b1a5e-51d9-4f13-b6e4-0b1e3e27e0dc", "subnet_ids": null, "scan_settings": {"arp_retries": null, "arp_rate_pps": null, "is_full_scan": false, "scan_rate_pps": null, "use_npcap_arp": false, "arp_scan_cutoff": null, "full_scan_interval": null, "port_scan_batch_size": null, "max_discovery_duration": null, "probe_raw_socket_ports": false, "trust_port_only_detections": false}, "host_naming_fallback": "BestService"}	Discovery	2026-09-15 05:37:18.553708+00	2026-12-25 19:53:06.264468+00	0	f	[]
cd5099a3-135e-4581-b6ff-9d5d6af418ad	b96af724-0f9c-4409-986d-90b1c2c124ff	d9503856-47aa-437a-a435-781c5c8682f1	{"type": "Historical", "results": {"error": "The daemon was idle while the server had it running this scan, and never reported how the scan ended", "phase": "Failed", "reason": "DaemonDroppedSession", "site_id": "b96af724-0f9c-4409-986d-90b1c2c124ff", "progress": 0, "warnings": [], "daemon_id": "d9503856-47aa-437a-a435-781c5c8682f1", "session_id": "c8b7e98c-df16-4cc6-88f2-82866bbb959f", "started_at": "2026-09-15T05:38:49.198136490Z", "finished_at": "2026-12-25T19:53:06.257439Z", "discovery_id": null, "daemon_version": "0.15.3", "discovery_type": {"type": "Unified", "host_id": "07c81ee1-8335-4c3c-9ae4-9df184fe7497", "subnet_ids": null, "scan_settings": {"arp_retries": null, "arp_rate_pps": null, "is_full_scan": false, "scan_rate_pps": null, "use_npcap_arp": false, "arp_scan_cutoff": null, "full_scan_interval": null, "port_scan_batch_size": null, "max_discovery_duration": null, "probe_raw_socket_ports": false, "trust_port_only_detections": false}, "host_naming_fallback": "BestService"}, "last_update_at": "2026-12-25T19:53:05.959655Z", "hosts_discovered": null, "estimated_remaining_secs": null}}	{"type": "Unified", "host_id": "07c81ee1-8335-4c3c-9ae4-9df184fe7497", "subnet_ids": null, "scan_settings": {"arp_retries": null, "arp_rate_pps": null, "is_full_scan": false, "scan_rate_pps": null, "use_npcap_arp": false, "arp_scan_cutoff": null, "full_scan_interval": null, "port_scan_batch_size": null, "max_discovery_duration": null, "probe_raw_socket_ports": false, "trust_port_only_detections": false}, "host_naming_fallback": "BestService"}	Discovery	2026-09-15 05:38:49.198136+00	2026-12-25 19:53:06.258451+00	0	f	[]
b376d6a2-e59f-4890-94df-2b6fc15443ad	b96af724-0f9c-4409-986d-90b1c2c124ff	d9503856-47aa-437a-a435-781c5c8682f1	{"type": "Historical", "results": {"error": "The daemon was idle while the server had it running this scan, and never reported how the scan ended", "phase": "Failed", "reason": "DaemonDroppedSession", "site_id": "b96af724-0f9c-4409-986d-90b1c2c124ff", "progress": 0, "warnings": [], "daemon_id": "d9503856-47aa-437a-a435-781c5c8682f1", "session_id": "901cf5c8-1989-4bf1-bf5d-e587ee211cda", "started_at": "2026-03-26T17:23:47.082705682Z", "finished_at": "2026-12-25T19:53:06.713153Z", "discovery_id": null, "daemon_version": "0.17.20", "discovery_type": {"type": "Unified", "host_id": "2bbce8eb-5555-41ef-b999-68a5af971278", "subnet_ids": null, "scan_settings": {"arp_retries": null, "arp_rate_pps": null, "is_full_scan": false, "scan_rate_pps": null, "use_npcap_arp": false, "arp_scan_cutoff": null, "full_scan_interval": null, "port_scan_batch_size": null, "max_discovery_duration": null, "probe_raw_socket_ports": false, "trust_port_only_detections": false}, "host_naming_fallback": "BestService"}, "last_update_at": "2026-12-25T19:53:06.282278Z", "hosts_discovered": null, "estimated_remaining_secs": null}}	{"type": "Unified", "host_id": "2bbce8eb-5555-41ef-b999-68a5af971278", "subnet_ids": null, "scan_settings": {"arp_retries": null, "arp_rate_pps": null, "is_full_scan": false, "scan_rate_pps": null, "use_npcap_arp": false, "arp_scan_cutoff": null, "full_scan_interval": null, "port_scan_batch_size": null, "max_discovery_duration": null, "probe_raw_socket_ports": false, "trust_port_only_detections": false}, "host_naming_fallback": "BestService"}	Discovery	2026-03-26 17:23:47.082705+00	2026-12-25 19:53:06.714157+00	0	f	[]
2f00662b-eac2-4926-b109-2adddae5cca0	b96af724-0f9c-4409-986d-90b1c2c124ff	d9503856-47aa-437a-a435-781c5c8682f1	{"type": "Historical", "results": {"error": "The daemon was idle while the server had it running this scan, and never reported how the scan ended", "phase": "Failed", "reason": "DaemonDroppedSession", "site_id": "b96af724-0f9c-4409-986d-90b1c2c124ff", "progress": 0, "warnings": [], "daemon_id": "d9503856-47aa-437a-a435-781c5c8682f1", "session_id": "485c7d46-bc1d-4c32-a425-5904751efe34", "started_at": "2026-10-03T03:55:31.060040280Z", "finished_at": "2026-12-25T19:53:07.077740Z", "discovery_id": null, "daemon_version": "0.14.2", "discovery_type": {"type": "Unified", "host_id": "8cbf3b63-69a1-4338-ad0d-29660d89568d", "subnet_ids": null, "scan_settings": {"arp_retries": null, "arp_rate_pps": null, "is_full_scan": false, "scan_rate_pps": null, "use_npcap_arp": false, "arp_scan_cutoff": null, "full_scan_interval": null, "port_scan_batch_size": null, "max_discovery_duration": null, "probe_raw_socket_ports": false, "trust_port_only_detections": false}, "host_naming_fallback": "BestService"}, "last_update_at": "2026-12-25T19:53:06.800849Z", "hosts_discovered": null, "estimated_remaining_secs": null}}	{"type": "Unified", "host_id": "8cbf3b63-69a1-4338-ad0d-29660d89568d", "subnet_ids": null, "scan_settings": {"arp_retries": null, "arp_rate_pps": null, "is_full_scan": false, "scan_rate_pps": null, "use_npcap_arp": false, "arp_scan_cutoff": null, "full_scan_interval": null, "port_scan_batch_size": null, "max_discovery_duration": null, "probe_raw_socket_ports": false, "trust_port_only_detections": false}, "host_naming_fallback": "BestService"}	Discovery	2026-10-03 03:55:31.06004+00	2026-12-25 19:53:07.078845+00	0	f	[]
456d6310-0b1c-46ac-9a3a-98ca0fe1799f	b96af724-0f9c-4409-986d-90b1c2c124ff	d9503856-47aa-437a-a435-781c5c8682f1	{"type": "Historical", "results": {"error": "The daemon was idle while the server had it running this scan, and never reported how the scan ended", "phase": "Failed", "reason": "DaemonDroppedSession", "site_id": "b96af724-0f9c-4409-986d-90b1c2c124ff", "progress": 0, "warnings": [], "daemon_id": "d9503856-47aa-437a-a435-781c5c8682f1", "session_id": "f0555e1a-a4e0-4d26-b3e1-2a1c581c337d", "started_at": "2026-02-09T15:41:37.848773295Z", "finished_at": "2026-12-25T19:53:08.284068Z", "discovery_id": null, "daemon_version": "0.17.7", "discovery_type": {"type": "SelfReport", "host_id": "9e1eeb2e-e918-4dea-a437-6a61a65f4497"}, "last_update_at": "2026-12-25T19:53:07.102904Z", "hosts_discovered": null, "estimated_remaining_secs": null}}	{"type": "SelfReport", "host_id": "9e1eeb2e-e918-4dea-a437-6a61a65f4497"}	Self Report — My Site	2026-02-09 15:41:37.848773+00	2026-12-25 19:53:08.285809+00	0	f	[]
e73765bd-73af-4633-adf9-51ac7e0b386a	b96af724-0f9c-4409-986d-90b1c2c124ff	d9503856-47aa-437a-a435-781c5c8682f1	{"type": "Historical", "results": {"error": "The daemon was idle while the server had it running this scan, and never reported how the scan ended", "phase": "Failed", "reason": "DaemonDroppedSession", "site_id": "b96af724-0f9c-4409-986d-90b1c2c124ff", "progress": 0, "warnings": [], "daemon_id": "d9503856-47aa-437a-a435-781c5c8682f1", "session_id": "2b6e6d22-4644-4cad-a850-04fb5896df10", "started_at": "2026-03-02T09:02:26.922912054Z", "finished_at": "2026-12-25T19:53:08.287089Z", "discovery_id": null, "daemon_version": "0.17.7", "discovery_type": {"type": "SelfReport", "host_id": "b6dcbdab-8ba5-4b12-8dee-5177af2cf702"}, "last_update_at": "2026-12-25T19:53:07.446115Z", "hosts_discovered": null, "estimated_remaining_secs": null}}	{"type": "SelfReport", "host_id": "b6dcbdab-8ba5-4b12-8dee-5177af2cf702"}	Self Report — My Site	2026-03-02 09:02:26.922912+00	2026-12-25 19:53:08.288776+00	0	f	[]
99cb7dd1-d045-4d88-87b4-6f8f22f3e9a5	b96af724-0f9c-4409-986d-90b1c2c124ff	d9503856-47aa-437a-a435-781c5c8682f1	{"type": "Historical", "results": {"error": "The daemon was idle while the server had it running this scan, and never reported how the scan ended", "phase": "Failed", "reason": "DaemonDroppedSession", "site_id": "b96af724-0f9c-4409-986d-90b1c2c124ff", "progress": 0, "warnings": [], "daemon_id": "d9503856-47aa-437a-a435-781c5c8682f1", "session_id": "1164516e-9bd1-4a5c-8fe8-182c9c6923d8", "started_at": "2026-03-31T18:30:47.557400890Z", "finished_at": "2026-12-25T19:53:08.290004Z", "discovery_id": null, "daemon_version": "0.17.7", "discovery_type": {"type": "Unified", "host_id": "52e0ccf9-3b92-408c-9a34-1bd2f053d047", "subnet_ids": null, "scan_settings": {"arp_retries": null, "arp_rate_pps": null, "is_full_scan": false, "scan_rate_pps": null, "use_npcap_arp": false, "arp_scan_cutoff": null, "full_scan_interval": null, "port_scan_batch_size": null, "max_discovery_duration": null, "probe_raw_socket_ports": false, "trust_port_only_detections": false}, "host_naming_fallback": "BestService"}, "last_update_at": "2026-12-25T19:53:07.820047Z", "hosts_discovered": null, "estimated_remaining_secs": null}}	{"type": "Unified", "host_id": "52e0ccf9-3b92-408c-9a34-1bd2f053d047", "subnet_ids": null, "scan_settings": {"arp_retries": null, "arp_rate_pps": null, "is_full_scan": false, "scan_rate_pps": null, "use_npcap_arp": false, "arp_scan_cutoff": null, "full_scan_interval": null, "port_scan_batch_size": null, "max_discovery_duration": null, "probe_raw_socket_ports": false, "trust_port_only_detections": false}, "host_naming_fallback": "BestService"}	Discovery	2026-03-31 18:30:47.5574+00	2026-12-25 19:53:08.291102+00	0	f	[]
ea3cb3b6-6f9d-4213-937a-290aad619b26	b96af724-0f9c-4409-986d-90b1c2c124ff	d9503856-47aa-437a-a435-781c5c8682f1	{"type": "Historical", "results": {"error": "The daemon was idle while the server had it running this scan, and never reported how the scan ended", "phase": "Failed", "reason": "DaemonDroppedSession", "site_id": "b96af724-0f9c-4409-986d-90b1c2c124ff", "progress": 0, "warnings": [], "daemon_id": "d9503856-47aa-437a-a435-781c5c8682f1", "session_id": "b9089e15-81e6-435a-90fe-db5b24561924", "started_at": "2026-02-09T15:42:07.840272212Z", "finished_at": "2026-12-25T19:53:08.293646Z", "discovery_id": null, "daemon_version": "0.17.7", "discovery_type": {"type": "Network", "subnet_ids": null, "snmp_credentials": {"daemon_os": null, "ip_overrides": [], "default_credential": null, "default_credential_id": null}, "host_naming_fallback": "BestService"}, "last_update_at": "2026-12-25T19:53:07.145681Z", "hosts_discovered": null, "estimated_remaining_secs": null}}	{"type": "Network", "subnet_ids": null, "snmp_credentials": {"daemon_os": null, "ip_overrides": [], "default_credential": null, "default_credential_id": null}, "host_naming_fallback": "BestService"}	Network Discovery — My Site	2026-02-09 15:42:07.840272+00	2026-12-25 19:53:08.29516+00	0	f	[]
5e79f998-6a92-4c29-bb00-d1c9ef8c023e	b96af724-0f9c-4409-986d-90b1c2c124ff	d9503856-47aa-437a-a435-781c5c8682f1	{"type": "Historical", "results": {"error": "The daemon was idle while the server had it running this scan, and never reported how the scan ended", "phase": "Failed", "reason": "DaemonDroppedSession", "site_id": "b96af724-0f9c-4409-986d-90b1c2c124ff", "progress": 0, "warnings": [], "daemon_id": "d9503856-47aa-437a-a435-781c5c8682f1", "session_id": "6bbb8f0d-ed69-4df8-81d6-8bc44cdf4380", "started_at": "2026-03-02T09:02:56.919081491Z", "finished_at": "2026-12-25T19:53:08.297278Z", "discovery_id": null, "daemon_version": "0.17.7", "discovery_type": {"type": "Network", "subnet_ids": null, "snmp_credentials": {"daemon_os": null, "ip_overrides": [], "default_credential": null, "default_credential_id": null}, "host_naming_fallback": "BestService"}, "last_update_at": "2026-12-25T19:53:07.486959Z", "hosts_discovered": null, "estimated_remaining_secs": null}}	{"type": "Network", "subnet_ids": null, "snmp_credentials": {"daemon_os": null, "ip_overrides": [], "default_credential": null, "default_credential_id": null}, "host_naming_fallback": "BestService"}	Network Discovery — My Site	2026-03-02 09:02:56.919081+00	2026-12-25 19:53:08.298857+00	0	f	[]
ccde6fc6-726b-441c-8e03-cb627fd859ee	b96af724-0f9c-4409-986d-90b1c2c124ff	d9503856-47aa-437a-a435-781c5c8682f1	{"type": "Historical", "results": {"error": "The daemon was idle while the server had it running this scan, and never reported how the scan ended", "phase": "Failed", "reason": "DaemonDroppedSession", "site_id": "b96af724-0f9c-4409-986d-90b1c2c124ff", "progress": 0, "warnings": [], "daemon_id": "d9503856-47aa-437a-a435-781c5c8682f1", "session_id": "18c3c94f-80cb-48e9-aedc-76dbc938706e", "started_at": "2026-03-31T18:35:21.063363405Z", "finished_at": "2026-12-25T19:53:08.300524Z", "discovery_id": null, "daemon_version": "0.17.7", "discovery_type": {"type": "Unified", "host_id": "f5245920-25e1-4d8b-b567-0f935961690d", "subnet_ids": null, "scan_settings": {"arp_retries": null, "arp_rate_pps": null, "is_full_scan": false, "scan_rate_pps": null, "use_npcap_arp": false, "arp_scan_cutoff": null, "full_scan_interval": null, "port_scan_batch_size": null, "max_discovery_duration": null, "probe_raw_socket_ports": false, "trust_port_only_detections": false}, "host_naming_fallback": "BestService"}, "last_update_at": "2026-12-25T19:53:07.920911Z", "hosts_discovered": null, "estimated_remaining_secs": null}}	{"type": "Unified", "host_id": "f5245920-25e1-4d8b-b567-0f935961690d", "subnet_ids": null, "scan_settings": {"arp_retries": null, "arp_rate_pps": null, "is_full_scan": false, "scan_rate_pps": null, "use_npcap_arp": false, "arp_scan_cutoff": null, "full_scan_interval": null, "port_scan_batch_size": null, "max_discovery_duration": null, "probe_raw_socket_ports": false, "trust_port_only_detections": false}, "host_naming_fallback": "BestService"}	Discovery	2026-03-31 18:35:21.063363+00	2026-12-25 19:53:08.301846+00	0	f	[]
f28d8107-f304-4f01-bca1-37073bca13e2	b96af724-0f9c-4409-986d-90b1c2c124ff	d9503856-47aa-437a-a435-781c5c8682f1	{"type": "Historical", "results": {"error": "The daemon was idle while the server had it running this scan, and never reported how the scan ended", "phase": "Failed", "reason": "DaemonDroppedSession", "site_id": "b96af724-0f9c-4409-986d-90b1c2c124ff", "progress": 0, "warnings": [], "daemon_id": "d9503856-47aa-437a-a435-781c5c8682f1", "session_id": "b5073709-1dc4-4f69-bab1-d17406b1b571", "started_at": "2026-07-29T04:22:21.659954694Z", "finished_at": "2026-12-25T19:53:08.707791Z", "discovery_id": null, "daemon_version": "0.14.1", "discovery_type": {"type": "Unified", "host_id": "c9547878-e75d-4a56-9e0e-9dfd4b3e37ad", "subnet_ids": null, "scan_settings": {"arp_retries": null, "arp_rate_pps": null, "is_full_scan": false, "scan_rate_pps": null, "use_npcap_arp": false, "arp_scan_cutoff": null, "full_scan_interval": null, "port_scan_batch_size": null, "max_discovery_duration": null, "probe_raw_socket_ports": false, "trust_port_only_detections": false}, "host_naming_fallback": "BestService"}, "last_update_at": "2026-12-25T19:53:08.373647Z", "hosts_discovered": null, "estimated_remaining_secs": null}}	{"type": "Unified", "host_id": "c9547878-e75d-4a56-9e0e-9dfd4b3e37ad", "subnet_ids": null, "scan_settings": {"arp_retries": null, "arp_rate_pps": null, "is_full_scan": false, "scan_rate_pps": null, "use_npcap_arp": false, "arp_scan_cutoff": null, "full_scan_interval": null, "port_scan_batch_size": null, "max_discovery_duration": null, "probe_raw_socket_ports": false, "trust_port_only_detections": false}, "host_naming_fallback": "BestService"}	Discovery	2026-07-29 04:22:21.659954+00	2026-12-25 19:53:08.709165+00	0	f	[]
44a75937-a4eb-49c8-83ea-bafe05f61eb3	b96af724-0f9c-4409-986d-90b1c2c124ff	d9503856-47aa-437a-a435-781c5c8682f1	{"type": "Historical", "results": {"error": "The daemon was idle while the server had it running this scan, and never reported how the scan ended", "phase": "Failed", "reason": "DaemonDroppedSession", "site_id": "b96af724-0f9c-4409-986d-90b1c2c124ff", "progress": 0, "warnings": [], "daemon_id": "d9503856-47aa-437a-a435-781c5c8682f1", "session_id": "890873b9-2054-463a-9fe8-11016f0d08f2", "started_at": "2026-07-29T04:17:17.562092815Z", "finished_at": "2026-12-25T19:53:08.712606Z", "discovery_id": null, "daemon_version": "0.14.1", "discovery_type": {"type": "Unified", "host_id": "f4930d3b-6bc0-42c1-b25c-bbf557bf56ce", "subnet_ids": null, "scan_settings": {"arp_retries": null, "arp_rate_pps": null, "is_full_scan": false, "scan_rate_pps": null, "use_npcap_arp": false, "arp_scan_cutoff": null, "full_scan_interval": null, "port_scan_batch_size": null, "max_discovery_duration": null, "probe_raw_socket_ports": false, "trust_port_only_detections": false}, "host_naming_fallback": "BestService"}, "last_update_at": "2026-12-25T19:53:08.320087Z", "hosts_discovered": null, "estimated_remaining_secs": null}}	{"type": "Unified", "host_id": "f4930d3b-6bc0-42c1-b25c-bbf557bf56ce", "subnet_ids": null, "scan_settings": {"arp_retries": null, "arp_rate_pps": null, "is_full_scan": false, "scan_rate_pps": null, "use_npcap_arp": false, "arp_scan_cutoff": null, "full_scan_interval": null, "port_scan_batch_size": null, "max_discovery_duration": null, "probe_raw_socket_ports": false, "trust_port_only_detections": false}, "host_naming_fallback": "BestService"}	Discovery	2026-07-29 04:17:17.562092+00	2026-12-25 19:53:08.713672+00	0	f	[]
0be4b730-0350-4bf9-b97d-3d566db2b961	b96af724-0f9c-4409-986d-90b1c2c124ff	d9503856-47aa-437a-a435-781c5c8682f1	{"type": "Historical", "results": {"error": "The daemon was idle while the server had it running this scan, and never reported how the scan ended", "phase": "Failed", "reason": "DaemonDroppedSession", "site_id": "b96af724-0f9c-4409-986d-90b1c2c124ff", "progress": 0, "warnings": [], "daemon_id": "d9503856-47aa-437a-a435-781c5c8682f1", "session_id": "30c1790e-6f3b-44f7-87be-9491e456edd0", "started_at": "2026-07-29T04:18:51.683205577Z", "finished_at": "2026-12-25T19:53:08.716527Z", "discovery_id": null, "daemon_version": "0.14.1", "discovery_type": {"type": "Unified", "host_id": "c9547878-e75d-4a56-9e0e-9dfd4b3e37ad", "subnet_ids": null, "scan_settings": {"arp_retries": null, "arp_rate_pps": null, "is_full_scan": false, "scan_rate_pps": null, "use_npcap_arp": false, "arp_scan_cutoff": null, "full_scan_interval": null, "port_scan_batch_size": null, "max_discovery_duration": null, "probe_raw_socket_ports": false, "trust_port_only_detections": false}, "host_naming_fallback": "BestService"}, "last_update_at": "2026-12-25T19:53:08.368504Z", "hosts_discovered": null, "estimated_remaining_secs": null}}	{"type": "Unified", "host_id": "c9547878-e75d-4a56-9e0e-9dfd4b3e37ad", "subnet_ids": null, "scan_settings": {"arp_retries": null, "arp_rate_pps": null, "is_full_scan": false, "scan_rate_pps": null, "use_npcap_arp": false, "arp_scan_cutoff": null, "full_scan_interval": null, "port_scan_batch_size": null, "max_discovery_duration": null, "probe_raw_socket_ports": false, "trust_port_only_detections": false}, "host_naming_fallback": "BestService"}	Discovery	2026-07-29 04:18:51.683205+00	2026-12-25 19:53:08.718471+00	0	f	[]
\.


--
-- Data for Name: discovery_subnets; Type: TABLE DATA; Schema: public; Owner: postgres
--

COPY public.discovery_subnets (discovery_id, subnet_id) FROM stdin;
\.


--
-- Data for Name: discovery_warnings; Type: TABLE DATA; Schema: public; Owner: postgres
--

COPY public.discovery_warnings (id, discovery_id, site_id, code, credential_id, host_id, remote_host_id, subnet_id, details, created_at) FROM stdin;
\.


--
-- Data for Name: entity_tags; Type: TABLE DATA; Schema: public; Owner: postgres
--

COPY public.entity_tags (id, entity_id, entity_type, tag_id, created_at, valid_from, valid_to, lineage_id, snapshot_id) FROM stdin;
996aa3a0-f535-4d63-b6f7-abab0775a2b6	f21cee3a-84b5-4039-981f-f13b892b95af	"Service"	8d8bcffb-ef0b-43d1-ac02-62ad73fa72ca	2026-12-25 19:52:38.504108+00	2026-12-25 19:52:38.504108+00	\N	\N	\N
\.


--
-- Data for Name: host_credentials; Type: TABLE DATA; Schema: public; Owner: postgres
--

COPY public.host_credentials (host_id, credential_id, ip_address_ids) FROM stdin;
\.


--
-- Data for Name: hosts; Type: TABLE DATA; Schema: public; Owner: postgres
--

COPY public.hosts (id, site_id, name, hostname, description, source, virtualization_metadata, created_at, updated_at, sys_descr, sys_object_id, sys_location, sys_contact, management_url, chassis_id, manufacturer, model, serial_number, sys_name, valid_from, valid_to, lineage_id, last_seen_at, last_discovery_id, first_discovery_id, snapshot_id, virtualization_service_id, firmware_revision, sys_descr_source, sys_object_id_source, sys_location_source, sys_contact_source, management_url_source, chassis_id_source, sys_name_source, manufacturer_source, model_source, serial_number_source, firmware_revision_source, name_source, software_revision, software_revision_source, hostname_source, os, os_source, virtualization_interface_id, asset_tag, asset_tag_source, matched_device_type, matched_device_type_source, dismissed_at, spanning_tree, spanning_tree_source) FROM stdin;
53cf4d7a-0ed6-452f-8bc6-4e4a3d611182	b96af724-0f9c-4409-986d-90b1c2c124ff	8570f4f91779	8570f4f91779	Scanopy daemon	{"type": "Discovery"}	null	2026-12-25 19:53:08.758908+00	2026-12-25 19:53:08.758908+00	\N	\N	\N	\N	\N	\N	\N	\N	\N	\N	2026-12-25 19:53:08.758908+00	\N	\N	2026-12-25 19:53:08.758908+00	\N	\N	\N	\N	\N	"Unspecified"	"Unspecified"	"Unspecified"	"Unspecified"	"Unspecified"	"Unspecified"	"Unspecified"	"Unspecified"	"Unspecified"	"Unspecified"	"Unspecified"	"Unspecified"	\N	"Unspecified"	"Unspecified"	\N	"Unspecified"	\N	\N	"Unspecified"	\N	"Unspecified"	\N	\N	"Unspecified"
548d51ee-2697-4f77-941e-d7f1f00dbc57	b96af724-0f9c-4409-986d-90b1c2c124ff	scanopy-daemon-serverpoll	11f39d31d600	\N	{"type": "Discovery"}	null	2026-12-25 19:45:04.705315+00	2026-12-25 19:52:38.482613+00	\N	\N	\N	\N	\N	\N	\N	\N	\N	\N	2026-12-25 19:45:04.705315+00	\N	\N	2026-12-25 19:51:17.210242+00	bf9a68e5-37cc-4e4a-a54b-9cae8ad1f10e	91da92b4-30fb-499f-8a70-60686ded95bc	\N	\N	\N	"Unspecified"	"Unspecified"	"Unspecified"	"Unspecified"	"Unspecified"	"Unspecified"	"Unspecified"	"Unspecified"	"Unspecified"	"Unspecified"	"Unspecified"	"Unspecified"	\N	"Unspecified"	"DaemonSelfReport"	{"name": "Ubuntu", "family": "Linux", "version": "26.4.0", "codename": "resolute", "kernel_version": "7.0.0-1024-azure"}	"DaemonSelfReport"	\N	\N	"Unspecified"	\N	"Unspecified"	\N	\N	"Unspecified"
e09082df-a63a-4359-a032-c59ced59d9f0	b96af724-0f9c-4409-986d-90b1c2c124ff	Scanopy Daemon	cc6e7584a41d	\N	{"type": "Discovery"}	null	2026-12-25 19:43:07.810475+00	2026-12-25 19:53:00.750697+00	\N	\N	\N	\N	\N	\N	\N	\N	\N	\N	2026-12-25 19:43:07.810475+00	\N	\N	2026-12-25 19:53:00.743571+00	7ec4be15-b6f2-4dbe-bf26-22460cff1be1	7ec4be15-b6f2-4dbe-bf26-22460cff1be1	\N	\N	\N	"Unspecified"	"Unspecified"	"Unspecified"	"Unspecified"	"Unspecified"	"Unspecified"	"Unspecified"	"Unspecified"	"Unspecified"	"Unspecified"	"Unspecified"	"ServiceMatch"	\N	"Unspecified"	"DaemonSelfReport"	{"name": "Ubuntu", "family": "Linux", "version": "26.4.0", "codename": "resolute", "kernel_version": "7.0.0-1024-azure"}	"DaemonSelfReport"	\N	\N	"Unspecified"	\N	"Unspecified"	\N	\N	"Unspecified"
\.


--
-- Data for Name: interface_neighbor_candidates; Type: TABLE DATA; Schema: public; Owner: postgres
--

COPY public.interface_neighbor_candidates (id, site_id, interface_id, lldp_chassis_id, lldp_port_id, lldp_sys_name, lldp_port_desc, lldp_mgmt_addr, lldp_sys_desc, cdp_device_id, cdp_port_id, cdp_platform, cdp_address, created_at, evidence_source) FROM stdin;
\.


--
-- Data for Name: interface_neighbor_hosts; Type: TABLE DATA; Schema: public; Owner: postgres
--

COPY public.interface_neighbor_hosts (id, site_id, interface_id, neighbor_host_id, neighbor_seen_at, created_at, updated_at, valid_from, valid_to, lineage_id, last_seen_at, last_discovery_id, first_discovery_id, snapshot_id, source) FROM stdin;
\.


--
-- Data for Name: interface_neighbor_interfaces; Type: TABLE DATA; Schema: public; Owner: postgres
--

COPY public.interface_neighbor_interfaces (id, site_id, interface_id, neighbor_interface_id, neighbor_seen_at, created_at, updated_at, valid_from, valid_to, lineage_id, last_seen_at, last_discovery_id, first_discovery_id, snapshot_id, source) FROM stdin;
\.


--
-- Data for Name: interfaces; Type: TABLE DATA; Schema: public; Owner: postgres
--

COPY public.interfaces (id, host_id, site_id, created_at, updated_at, if_index, if_descr, if_alias, if_type, speed_bps, admin_status, oper_status, mac_address, ip_address_id, if_name, fdb_macs, native_vlan_id, vlan_ids, valid_from, valid_to, lineage_id, last_seen_at, last_discovery_id, first_discovery_id, snapshot_id, mac_address_source, ip_configured, interface_source, fdb_macs_source, vlan_membership_source) FROM stdin;
\.


--
-- Data for Name: invites; Type: TABLE DATA; Schema: public; Owner: postgres
--

COPY public.invites (id, organization_id, permissions, url, created_by, created_at, updated_at, expires_at, send_to) FROM stdin;
\.


--
-- Data for Name: ip_addresses; Type: TABLE DATA; Schema: public; Owner: postgres
--

COPY public.ip_addresses (id, site_id, host_id, subnet_id, ip_address, mac_address, name, "position", created_at, updated_at, valid_from, valid_to, lineage_id, last_seen_at, last_discovery_id, first_discovery_id, snapshot_id, mac_address_source, ip_address_source) FROM stdin;
2cb3fe46-06dd-4d71-b186-e7e3cdf3fe1b	b96af724-0f9c-4409-986d-90b1c2c124ff	53cf4d7a-0ed6-452f-8bc6-4e4a3d611182	1d02490c-9921-4823-bf70-1838de3c4f1c	172.25.0.4	1a:65:26:47:b1:16	eth0	0	2026-12-25 19:53:08.758908+00	2026-12-25 19:53:08.758908+00	2026-12-25 19:53:08.758908+00	\N	\N	2026-12-25 19:53:08.758908+00	\N	\N	\N	"Unspecified"	"Unspecified"
\.


--
-- Data for Name: organizations; Type: TABLE DATA; Schema: public; Owner: postgres
--

COPY public.organizations (id, name, stripe_customer_id, plan, plan_status, created_at, updated_at, has_payment_method, trial_end_date, use_case, last_paused_at, trial_extended_used, last_downgrade_at, last_downgrade_from_plan, last_discount_at, discount_save_offer_percent_off, discount_save_offer_active_until, next_renewal_at, notifications, license_paid_through, license_checkin_at, license_key_version, license_entitlement, license_entitlement_at, license_key_issued_at, license_key_type, bills_by_invoice, license_server_version, setup, use_case_other, intents, intent_other, license_unpaid_from) FROM stdin;
9a74197b-11dc-4942-8c90-f02506cd622d	My Organization	\N	{"rate": "Month", "type": "Community", "base_cents": 0, "trial_days": 0}	active	2026-12-25 19:43:07.634305+00	2026-12-25 19:45:04.396395+00	f	\N	other	\N	f	\N	null	\N	\N	\N	\N	{"hosts": "None", "seats": "None", "sites": "None", "issues_open": [], "issues_reported": [], "setup_items_open": [], "inactivity_notices": null, "issue_digest_sent_at": null, "setup_digest_sent_at": null, "setup_items_reported": [], "trial_notice_sent_for": null, "failed_payment_reported": null, "renewal_reminder_sent_for": null, "license_over_instance_limit": false, "license_silence_reported_for": null, "airgap_expiry_notified_through": null}	\N	\N	0	\N	\N	\N	\N	f	\N	["InstallDaemon", "RunFirstScan"]	\N	\N	\N	\N
\.


--
-- Data for Name: ports; Type: TABLE DATA; Schema: public; Owner: postgres
--

COPY public.ports (id, site_id, host_id, port_number, protocol, port_type, created_at, updated_at, valid_from, valid_to, lineage_id, last_seen_at, last_discovery_id, first_discovery_id, snapshot_id, port_source) FROM stdin;
62c2afd7-7659-43a8-9606-9afc72cefc4c	b96af724-0f9c-4409-986d-90b1c2c124ff	53cf4d7a-0ed6-452f-8bc6-4e4a3d611182	60073	Tcp	Custom	2026-12-25 19:53:08.758908+00	2026-12-25 19:53:08.758908+00	2026-12-25 19:53:08.758908+00	\N	\N	2026-12-25 19:53:08.758908+00	\N	\N	\N	"Unspecified"
\.


--
-- Data for Name: release_announcements; Type: TABLE DATA; Schema: public; Owner: postgres
--

COPY public.release_announcements (id, version, email_sent_at, created_at, updated_at) FROM stdin;
f7a37553-a114-47b7-9329-00c2fa1b72d9	0.20.8	\N	2026-12-25 19:42:08.453994+00	2026-12-25 19:42:08.453994+00
\.


--
-- Data for Name: server_instance; Type: TABLE DATA; Schema: public; Owner: postgres
--

COPY public.server_instance (id, created_at, updated_at, last_request_origin, last_request_origin_at, forwarded_header_seen_at, email_last_error, email_last_error_at) FROM stdin;
\.


--
-- Data for Name: servers; Type: TABLE DATA; Schema: public; Owner: postgres
--

COPY public.servers (id, organization_id, instance_id, server_version, last_seen_ip, non_production, first_seen_at, last_seen_at, active_since, created_at, updated_at, entitlement_expires_at, key_type, name, confirmed_running, install_settings, install_report) FROM stdin;
\.


--
-- Data for Name: services; Type: TABLE DATA; Schema: public; Owner: postgres
--

COPY public.services (id, site_id, created_at, updated_at, name, host_id, service_definition, virtualization_metadata, source, "position", valid_from, valid_to, lineage_id, last_seen_at, last_discovery_id, first_discovery_id, snapshot_id, virtualization_service_id, detected_definition) FROM stdin;
8a897619-83a3-4426-8407-140c07eaa6de	b96af724-0f9c-4409-986d-90b1c2c124ff	2026-12-25 19:53:08.758908+00	2026-12-25 19:53:08.758908+00	Scanopy Daemon	53cf4d7a-0ed6-452f-8bc6-4e4a3d611182	"Scanopy Daemon"	null	{"type": "DiscoveryWithMatch", "details": {"reason": {"data": "Scanopy Daemon self-report", "type": "reason"}, "confidence": "Certain"}}	0	2026-12-25 19:53:08.758908+00	\N	\N	2026-12-25 19:53:08.758908+00	\N	\N	\N	\N	\N
\.


--
-- Data for Name: shares; Type: TABLE DATA; Schema: public; Owner: postgres
--

COPY public.shares (id, topology_id, site_id, created_by, name, is_enabled, expires_at, password_hash, allowed_domains, options, created_at, updated_at, enabled_views) FROM stdin;
\.


--
-- Data for Name: site_assignments; Type: TABLE DATA; Schema: public; Owner: postgres
--

COPY public.site_assignments (id, organization_id, user_id, api_key_id, invite_id, role, site_id, created_at) FROM stdin;
a3521a8d-4985-4c10-b486-8d6e8f0804bf	9a74197b-11dc-4942-8c90-f02506cd622d	68c02b8e-13fb-4dae-b018-283a16267cce	\N	\N	Admin	\N	2026-12-25 19:53:24.292446+00
f29578c7-45cf-4bec-bb6a-3f02ade42172	9a74197b-11dc-4942-8c90-f02506cd622d	947a58de-06d7-47a8-923b-22f7fe9e616a	\N	\N	Admin	\N	2026-12-25 19:53:24.292446+00
\.


--
-- Data for Name: site_credentials; Type: TABLE DATA; Schema: public; Owner: postgres
--

COPY public.site_credentials (site_id, credential_id) FROM stdin;
b96af724-0f9c-4409-986d-90b1c2c124ff	9f776210-2afc-4a43-8108-d543507e6f1f
\.


--
-- Data for Name: sites; Type: TABLE DATA; Schema: public; Owner: postgres
--

COPY public.sites (id, name, created_at, updated_at, organization_id, stale_after_hours) FROM stdin;
b96af724-0f9c-4409-986d-90b1c2c124ff	My Site	2026-12-25 19:43:07.696622+00	2026-12-25 19:43:07.696622+00	9a74197b-11dc-4942-8c90-f02506cd622d	\N
\.


--
-- Data for Name: snapshots; Type: TABLE DATA; Schema: public; Owner: postgres
--

COPY public.snapshots (id, site_id, taken_at, created_by_user_id, created_at, updated_at) FROM stdin;
\.


--
-- Data for Name: subnet_vlans; Type: TABLE DATA; Schema: public; Owner: postgres
--

COPY public.subnet_vlans (id, subnet_id, vlan_id, created_at, valid_from, valid_to, lineage_id, snapshot_id, source) FROM stdin;
\.


--
-- Data for Name: subnets; Type: TABLE DATA; Schema: public; Owner: postgres
--

COPY public.subnets (id, site_id, created_at, updated_at, cidr, name, description, subnet_type, source, valid_from, valid_to, lineage_id, last_seen_at, last_discovery_id, first_discovery_id, snapshot_id, virtualization_service_id, cidr_source, name_source, subnet_type_source) FROM stdin;
1d02490c-9921-4823-bf70-1838de3c4f1c	b96af724-0f9c-4409-986d-90b1c2c124ff	1970-01-01 00:00:00+00	2026-02-02 14:20:51.218967+00	"172.25.0.0/28"	172.25.0.0/28	\N	Lan	{"type": "Discovery"}	1970-01-01 00:00:00+00	\N	\N	1970-01-01 00:00:00+00	\N	\N	\N	\N	"Unspecified"	"Unspecified"	"Unspecified"
9b5af09c-efe4-4bd5-aa4a-d48a4bb5e8df	b96af724-0f9c-4409-986d-90b1c2c124ff	2026-12-25 19:53:23.672284+00	2026-12-25 19:53:23.672284+00	"10.1.0.0/24"	Blocked Subnet	\N	Lan	{"type": "Manual"}	2026-12-25 19:53:23.672284+00	\N	\N	2026-12-25 19:53:23.672284+00	\N	\N	\N	\N	"Manual"	"Manual"	"Manual"
\.


--
-- Data for Name: tag_groups; Type: TABLE DATA; Schema: public; Owner: postgres
--

COPY public.tag_groups (id, organization_id, name, description, group_type, entity_types, ordered, created_at, updated_at) FROM stdin;
43e3d426-8416-4e4e-9306-8f8f24556537	9a74197b-11dc-4942-8c90-f02506cd622d	Application	What each entity is part of. A service inherits its host's application tag, and the Application view groups by it.	Application	\N	f	2026-12-25 19:43:07.672542+00	2026-12-25 19:43:07.672542+00
0ece838c-44ef-43b2-8a08-ad2fd86feead	9a74197b-11dc-4942-8c90-f02506cd622d	Status	Where an asset is in its lifecycle.	Status	\N	t	2026-12-25 19:43:07.674991+00	2026-12-25 19:43:07.674991+00
9d3bebe2-1adf-4a44-a41f-1a4be8b57732	9a74197b-11dc-4942-8c90-f02506cd622d	Visibility	Entities holding a tag of this group are left out of every topology.	Visibility	\N	f	2026-12-25 19:43:07.679288+00	2026-12-25 19:43:07.679288+00
48afdab7-011f-4442-985b-18b8714835de	9a74197b-11dc-4942-8c90-f02506cd622d	Network Tier	Which row of the L2 map a host sits in, top row first. A tag here overrides the row spanning tree or link distance gives it.	NetworkTier	\N	t	2026-12-25 19:43:07.684927+00	2026-12-25 19:43:07.684927+00
f316e630-afa6-4c4d-be4d-580a04fa1963	9a74197b-11dc-4942-8c90-f02506cd622d	Client	Tag a site with the client it serves, so the Sites tab can list sites under each client.	Client	\N	f	2026-12-25 19:43:07.687248+00	2026-12-25 19:43:07.687248+00
b84156c5-4347-4898-8604-546df3b57dc5	9a74197b-11dc-4942-8c90-f02506cd622d	Environment	Which stage of delivery an asset serves.	Custom	\N	t	2026-12-25 19:43:07.745238+00	2026-12-25 19:43:07.745238+00
db401e57-60c0-46fc-b8b8-5f34fe38784f	9a74197b-11dc-4942-8c90-f02506cd622d	Criticality	How much an outage of the asset costs.	Custom	\N	t	2026-12-25 19:43:07.746318+00	2026-12-25 19:43:07.746318+00
05102f95-7c2f-4918-bbc9-894b7af9ec5a	9a74197b-11dc-4942-8c90-f02506cd622d	Management	Who administers the asset.	Custom	\N	t	2026-12-25 19:43:07.747182+00	2026-12-25 19:43:07.747182+00
\.


--
-- Data for Name: tags; Type: TABLE DATA; Schema: public; Owner: postgres
--

COPY public.tags (id, organization_id, name, description, created_at, updated_at, color, valid_from, valid_to, lineage_id, snapshot_id, icon, tag_group_id, "position", source) FROM stdin;
39782e8c-078b-40ef-b4c1-c6754299bcd4	9a74197b-11dc-4942-8c90-f02506cd622d	Hidden	Left out of topology.	2026-12-25 19:43:07.681761+00	2026-12-25 19:43:07.681761+00	Gray	2026-12-25 19:43:07.681761+00	\N	\N	\N	eye-off	9d3bebe2-1adf-4a44-a41f-1a4be8b57732	\N	{"type": "System"}
75ca4ec8-a4a5-4e5e-8883-07be920aa374	9a74197b-11dc-4942-8c90-f02506cd622d	Planned	Ordered or scheduled, not yet in service	2026-12-25 19:43:07.75065+00	2026-12-25 19:43:07.75065+00	Blue	2026-12-25 19:43:07.75065+00	\N	\N	\N	calendar-clock	0ece838c-44ef-43b2-8a08-ad2fd86feead	1	{"type": "System"}
3783be42-7ef7-403b-8856-43da13f85093	9a74197b-11dc-4942-8c90-f02506cd622d	Active	In service	2026-12-25 19:43:07.750662+00	2026-12-25 19:43:07.750662+00	Green	2026-12-25 19:43:07.750662+00	\N	\N	\N	circle-check	0ece838c-44ef-43b2-8a08-ad2fd86feead	2	{"type": "System"}
f2aedfe7-733a-4046-9fa7-220fbe82a25a	9a74197b-11dc-4942-8c90-f02506cd622d	Decommissioning	Being retired; still on the network	2026-12-25 19:43:07.750664+00	2026-12-25 19:43:07.750664+00	Orange	2026-12-25 19:43:07.750664+00	\N	\N	\N	hourglass	0ece838c-44ef-43b2-8a08-ad2fd86feead	3	{"type": "System"}
ec163cee-24f4-431d-9149-4243579988e3	9a74197b-11dc-4942-8c90-f02506cd622d	Decommissioned	Retired from service; kept for the record	2026-12-25 19:43:07.750665+00	2026-12-25 19:43:07.750665+00	Gray	2026-12-25 19:43:07.750665+00	\N	\N	\N	archive	0ece838c-44ef-43b2-8a08-ad2fd86feead	4	{"type": "System"}
22053b1a-f000-4ce6-8f6d-63b902af617d	9a74197b-11dc-4942-8c90-f02506cd622d	Production	Serves live users and business traffic	2026-12-25 19:43:07.750678+00	2026-12-25 19:43:07.750678+00	Red	2026-12-25 19:43:07.750678+00	\N	\N	\N	server	b84156c5-4347-4898-8604-546df3b57dc5	1	{"type": "System"}
fb0e31f8-4eb5-43f8-a599-b51c2081ed01	9a74197b-11dc-4942-8c90-f02506cd622d	Staging	A pre-release copy of production for final testing	2026-12-25 19:43:07.750694+00	2026-12-25 19:43:07.750694+00	Amber	2026-12-25 19:43:07.750694+00	\N	\N	\N	flask-conical	b84156c5-4347-4898-8604-546df3b57dc5	2	{"type": "System"}
4c154e6e-1d20-47ec-b9c2-b2f1b3b2d9a2	9a74197b-11dc-4942-8c90-f02506cd622d	Development	Used to build and test changes	2026-12-25 19:43:07.750696+00	2026-12-25 19:43:07.750696+00	Blue	2026-12-25 19:43:07.750696+00	\N	\N	\N	code	b84156c5-4347-4898-8604-546df3b57dc5	3	{"type": "System"}
dd04f2eb-501b-47b5-9341-9e898758e923	9a74197b-11dc-4942-8c90-f02506cd622d	Lab	Test bench or experimental equipment	2026-12-25 19:43:07.750696+00	2026-12-25 19:43:07.750696+00	Purple	2026-12-25 19:43:07.750696+00	\N	\N	\N	test-tube	b84156c5-4347-4898-8604-546df3b57dc5	4	{"type": "System"}
b75d5031-1508-4173-8427-4ebe25ab0ecf	9a74197b-11dc-4942-8c90-f02506cd622d	Critical	An outage stops the business	2026-12-25 19:43:07.750707+00	2026-12-25 19:43:07.750707+00	Red	2026-12-25 19:43:07.750707+00	\N	\N	\N	siren	db401e57-60c0-46fc-b8b8-5f34fe38784f	1	{"type": "System"}
29ecc8c9-fd69-4e58-86a4-f285eab1c286	9a74197b-11dc-4942-8c90-f02506cd622d	High	An outage disrupts many people	2026-12-25 19:43:07.750708+00	2026-12-25 19:43:07.750708+00	Orange	2026-12-25 19:43:07.750708+00	\N	\N	\N	arrow-up	db401e57-60c0-46fc-b8b8-5f34fe38784f	2	{"type": "System"}
5f307871-b3e8-447c-87dd-6d63fddcf4c0	9a74197b-11dc-4942-8c90-f02506cd622d	Medium	An outage disrupts some people	2026-12-25 19:43:07.750708+00	2026-12-25 19:43:07.750708+00	Yellow	2026-12-25 19:43:07.750708+00	\N	\N	\N	minus	db401e57-60c0-46fc-b8b8-5f34fe38784f	3	{"type": "System"}
87ae0fea-774b-43c7-9583-087af647b3e5	9a74197b-11dc-4942-8c90-f02506cd622d	Low	An outage has little impact	2026-12-25 19:43:07.750709+00	2026-12-25 19:43:07.750709+00	Gray	2026-12-25 19:43:07.750709+00	\N	\N	\N	arrow-down	db401e57-60c0-46fc-b8b8-5f34fe38784f	4	{"type": "System"}
653b7490-0ea5-45af-b754-3a921aa72deb	9a74197b-11dc-4942-8c90-f02506cd622d	Managed	Administered by your IT team	2026-12-25 19:43:07.75072+00	2026-12-25 19:43:07.75072+00	Green	2026-12-25 19:43:07.75072+00	\N	\N	\N	shield-check	05102f95-7c2f-4918-bbc9-894b7af9ec5a	1	{"type": "System"}
ed1ebc4b-97d8-410b-9b96-fb126f3fc108	9a74197b-11dc-4942-8c90-f02506cd622d	Unmanaged	Administered by no one, such as a personal device	2026-12-25 19:43:07.750721+00	2026-12-25 19:43:07.750721+00	Orange	2026-12-25 19:43:07.750721+00	\N	\N	\N	shield-question-mark	05102f95-7c2f-4918-bbc9-894b7af9ec5a	2	{"type": "System"}
1f7d28f9-2ca5-4393-a866-4b8e0facbe0e	9a74197b-11dc-4942-8c90-f02506cd622d	Third-party	Administered by a vendor or another organization	2026-12-25 19:43:07.750721+00	2026-12-25 19:43:07.750721+00	Blue	2026-12-25 19:43:07.750721+00	\N	\N	\N	handshake	05102f95-7c2f-4918-bbc9-894b7af9ec5a	3	{"type": "System"}
db7b9c01-d0a2-4ab3-ba63-808616f8313d	9a74197b-11dc-4942-8c90-f02506cd622d	Core	Top row of the L2 map: the switches the network converges on	2026-12-25 19:43:07.750725+00	2026-12-25 19:43:07.750725+00	Purple	2026-12-25 19:43:07.750725+00	\N	\N	\N	merge	48afdab7-011f-4442-985b-18b8714835de	1	{"type": "System"}
68baa919-9660-4944-bb70-7580a72d9b8e	9a74197b-11dc-4942-8c90-f02506cd622d	Distribution	Second row: switches that aggregate access switches	2026-12-25 19:43:07.750726+00	2026-12-25 19:43:07.750726+00	Indigo	2026-12-25 19:43:07.750726+00	\N	\N	\N	split	48afdab7-011f-4442-985b-18b8714835de	2	{"type": "System"}
e841cab2-7e8a-496f-9d66-7afdc21f881e	9a74197b-11dc-4942-8c90-f02506cd622d	Access	Third row: switches that endpoints plug into	2026-12-25 19:43:07.750729+00	2026-12-25 19:43:07.750729+00	Sky	2026-12-25 19:43:07.750729+00	\N	\N	\N	cable	48afdab7-011f-4442-985b-18b8714835de	3	{"type": "System"}
8d8bcffb-ef0b-43d1-ac02-62ad73fa72ca	9a74197b-11dc-4942-8c90-f02506cd622d	Integration Test Tag	\N	2026-12-25 19:52:38.48776+00	2026-12-25 19:52:38.48776+00	Yellow	2026-12-25 19:52:38.48776+00	\N	\N	\N	\N	\N	\N	{"type": "Manual"}
9c7ef188-5868-41ef-a0be-74d128c8e552	9a74197b-11dc-4942-8c90-f02506cd622d	Test Tag	\N	2026-12-25 19:53:22.687957+00	2026-12-25 19:53:22.687957+00	Yellow	2026-12-25 19:53:22.687957+00	2026-12-25 19:53:22.707538+00	aa0ffd31-2fdc-4628-9484-300b9b24ce4b	\N	\N	\N	\N	{"type": "Manual"}
aa0ffd31-2fdc-4628-9484-300b9b24ce4b	9a74197b-11dc-4942-8c90-f02506cd622d	Updated Tag	\N	2026-12-25 19:53:22.687957+00	2026-12-25 19:53:22.70817+00	Yellow	2026-12-25 19:53:22.707538+00	2026-12-25 19:53:22.724488+00	\N	\N	\N	\N	\N	{"type": "Manual"}
\.


--
-- Data for Name: terms_acceptances; Type: TABLE DATA; Schema: public; Owner: postgres
--

COPY public.terms_acceptances (id, created_at, user_id, organization_id, email, organization_name, terms_version, ip_address, method, oidc_provider, user_deleted_at) FROM stdin;
\.


--
-- Data for Name: topologies; Type: TABLE DATA; Schema: public; Owner: postgres
--

COPY public.topologies (id, site_id, options, created_at, updated_at) FROM stdin;
b45e90e6-2ef3-4ae3-8970-c8e9e7f81fb4	b96af724-0f9c-4409-986d-90b1c2c124ff	{"local": {"tag_filter": {}, "bundle_edges": true, "show_minimap": true, "edge_coloring": {}, "no_fade_edges": false, "hide_edge_types": {"L3Logical": ["Hypervisor", "SameContainer"], "Workloads": ["RequestPath", "HubAndSpoke", "PhysicalLink", "NeighborLink"], "L2Physical": ["SameHost"], "Application": ["ContainerRuntime"]}, "show_container_names": true}, "request": {"element_sort": {}, "element_rules": [{"id": "aebef5c3-5a81-47f3-9b81-82393a83fc80", "rule": "ByTrunkPort"}, {"id": "18a2c62b-3641-45d3-bb76-50f49247690d", "rule": "ByVLAN"}, {"id": "d71a9bfc-e5bc-4060-8e77-7d23e9c39477", "rule": "ByPortOpStatus"}, {"id": "b3c72aee-fdda-41ac-8c8a-1b37f4f98c3c", "rule": {"ByServiceCategory": {"title": "Infrastructure", "categories": ["NetworkCore", "NetworkAccess", "NetworkAppliance", "RemoteAccess", "Workstation", "Mobile", "IoT", "Printer", "OpenPorts", "NetworkIdentities"], "is_infra_rule": true}}}, {"id": "6d8d78a2-4fe3-4006-8fd0-062f611fcf4a", "rule": {"ByTag": {"title": null, "tag_ids": []}}}, {"id": "243cb4d4-da31-466d-9b1d-030e917a3163", "rule": "ByDeviceType"}, {"id": "0c16f9da-8818-44eb-8787-5dbffe959934", "rule": "ByHypervisor"}, {"id": "0ec01875-d606-420f-afb3-f4ab534dcf64", "rule": "ByContainerRuntime"}, {"id": "3c95974d-ba9b-4065-8fc1-f8f43071c9ef", "rule": "ByStack"}], "hide_entities": {}, "container_rules": {"L3Logical": [{"id": "819d8263-a5ec-4c8a-84a3-406e689924e3", "rule": "BySubnet"}, {"id": "25dbbe71-4265-4b78-aa0f-a0508cc42f40", "rule": "MergeContainerBridges"}], "Workloads": [{"id": "077df5d5-2362-431e-b731-9c32846a35cc", "rule": "ByHost"}], "L2Physical": [{"id": "077df5d5-2362-431e-b731-9c32846a35cc", "rule": "ByHost"}], "Application": [{"id": "2e1cb80a-ad4c-43a4-957a-af70fb08dbcc", "rule": {"ByApplication": {"tag_ids": []}}}]}, "hide_metadata_values": {"L3Logical": {"Service": {"Category": ["OpenPorts"]}}, "Workloads": {"Service": {"Category": ["OpenPorts"]}}, "L2Physical": {"Service": {"Category": ["OpenPorts"]}, "Interface": {"LinkState": ["Unlinked"]}}, "Application": {"Service": {"Category": ["OpenPorts"]}}}}}	2026-12-25 19:43:07.728027+00	2026-12-25 19:43:07.728027+00
\.


--
-- Data for Name: user_api_keys; Type: TABLE DATA; Schema: public; Owner: postgres
--

COPY public.user_api_keys (id, key, user_id, organization_id, permissions, name, created_at, updated_at, last_used, expires_at, is_enabled, key_type) FROM stdin;
\.


--
-- Data for Name: users; Type: TABLE DATA; Schema: public; Owner: postgres
--

COPY public.users (id, created_at, updated_at, password_hash, oidc_provider, oidc_subject, oidc_linked_at, email, organization_id, permissions, tags, terms_accepted_at, email_verified, email_verification_token, email_verification_expires, password_reset_token, password_reset_expires, pending_email, email_settings, session_epoch, display_settings, email_unsubscribe_token, release_notes_seen_version, terms_notice_version, last_login_at) FROM stdin;
68c02b8e-13fb-4dae-b018-283a16267cce	2026-12-25 19:43:07.637579+00	2026-12-25 19:53:22.405329+00	$argon2id$v=19$m=19456,t=2,p=1$9vfSLp2CMnRiu5HkvhVXww$OhNXWjukzrcKjJvpFCFut0BJxhmRIf9Cc3XDSOEW8vs	\N	\N	\N	user@gmail.com	9a74197b-11dc-4942-8c90-f02506cd622d	Owner	{}	\N	t	\N	\N	\N	\N	\N	{"issue_alerts": true, "issue_digest": true, "product_updates": true, "trial_and_usage": true, "discovery_digest": true, "product_onboarding": true}	0	{"clock": "browser_default", "time_zone": null, "date_order": "browser_default", "timestamps": "relative", "week_start": "monday", "table_density": "compact"}	\N	0.20.8	\N	2026-12-25 19:53:22.404165+00
947a58de-06d7-47a8-923b-22f7fe9e616a	2026-12-25 19:53:23.365378+00	2026-12-25 19:53:23.365378+00	\N	\N	\N	\N	user@example.com	9a74197b-11dc-4942-8c90-f02506cd622d	Owner	{}	\N	f	\N	\N	\N	\N	\N	{"issue_alerts": true, "issue_digest": true, "product_updates": true, "trial_and_usage": true, "discovery_digest": true, "product_onboarding": true}	0	{"clock": "browser_default", "time_zone": null, "date_order": "browser_default", "timestamps": "relative", "week_start": "monday", "table_density": "compact"}	\N	\N	\N	2026-12-25 19:53:23.365374+00
\.


--
-- Data for Name: vlans; Type: TABLE DATA; Schema: public; Owner: postgres
--

COPY public.vlans (id, vlan_number, name, description, site_id, source, created_at, updated_at, valid_from, valid_to, lineage_id, last_seen_at, last_discovery_id, first_discovery_id, snapshot_id, name_source) FROM stdin;
\.


--
-- Data for Name: session; Type: TABLE DATA; Schema: tower_sessions; Owner: postgres
--

COPY tower_sessions.session (id, data, expiry_date) FROM stdin;
lpj3sumxSy9VMCmpEOLsvw	\\x93c410bfece210a92930552f4bb1e9b2f7989682ad73657373696f6e5f65706f636800a7757365725f6964d92436386330326238652d313366622d346461652d623031382d32383361313632363763636599cd07eb01132b07ce275d5c2d000000	2027-01-01 19:43:07.660429+00
25PoX4D6emr3YihkKPruMQ	\\x93c41031eefa28642862f76a7afa805fe893db83ad73657373696f6e5f65706f636800a7757365725f6964d92436386330326238652d313366622d346461652d623031382d323833613136323637636365ad70656e64696e675f736574757085a7616e737765727382ac696e74656e745f6f74686572c0a7696e74656e7473c0ab66697273745f746f756368c0a86f72675f6e616d65af4d79204f7267616e697a6174696f6ea47369746582a46e616d65a74d792053697465a7736974655f6964d92434313337363132302d326439612d343538362d386132392d643732663965616634376361a87573655f63617365a56f7468657299cd07eb01133427ce07104c31000000	2027-01-01 19:52:39.118508+00
ipp-7CKB1utJqNorl7S_ww	\\x93c410c3bfb4972bdaa849ebd68122ec7e9a8a83ad70656e64696e675f736574757085a7616e737765727382ac696e74656e745f6f74686572c0a7696e74656e7473c0ab66697273745f746f756368c0a86f72675f6e616d65af4d79204f7267616e697a6174696f6ea47369746582a46e616d65a74d792053697465a7736974655f6964d92438613938373634312d376130322d343437612d613231392d383839366530663738303637a87573655f63617365a56f74686572ad73657373696f6e5f65706f636800a7757365725f6964d92436386330326238652d313366622d346461652d623031382d32383361313632363763636599cd07eb01133509ce0a6976b6000000	2027-01-01 19:53:09.174683+00
FNDH183rbl801vLyPEs-Fg	\\x93c410163e4b3cf2f2d6345f6eebcdd7c7d01483ad73657373696f6e5f65706f636800ad70656e64696e675f736574757085a7616e737765727382ac696e74656e745f6f74686572c0a7696e74656e7473c0ab66697273745f746f756368c0a86f72675f6e616d65af4d79204f7267616e697a6174696f6ea47369746582a46e616d65a74d792053697465a7736974655f6964d92432656530373936312d386636302d343763642d396237312d653435313735386365376439a87573655f63617365a56f74686572a7757365725f6964d92436386330326238652d313366622d346461652d623031382d32383361313632363763636599cd07eb01133516ce18447a1a000000	2027-01-01 19:53:22.40714+00
\.


--
-- Name: _sqlx_migrations _sqlx_migrations_pkey; Type: CONSTRAINT; Schema: public; Owner: postgres
--

ALTER TABLE ONLY public._sqlx_migrations
    ADD CONSTRAINT _sqlx_migrations_pkey PRIMARY KEY (version);


--
-- Name: api_keys api_keys_key_key; Type: CONSTRAINT; Schema: public; Owner: postgres
--

ALTER TABLE ONLY public.api_keys
    ADD CONSTRAINT api_keys_key_key UNIQUE (key);


--
-- Name: api_keys api_keys_pkey; Type: CONSTRAINT; Schema: public; Owner: postgres
--

ALTER TABLE ONLY public.api_keys
    ADD CONSTRAINT api_keys_pkey PRIMARY KEY (id);


--
-- Name: bindings bindings_pkey; Type: CONSTRAINT; Schema: public; Owner: postgres
--

ALTER TABLE ONLY public.bindings
    ADD CONSTRAINT bindings_pkey PRIMARY KEY (id);


--
-- Name: credentials credentials_pkey; Type: CONSTRAINT; Schema: public; Owner: postgres
--

ALTER TABLE ONLY public.credentials
    ADD CONSTRAINT credentials_pkey PRIMARY KEY (id);


--
-- Name: daemon_interfaced_subnets daemon_interfaced_subnets_pkey; Type: CONSTRAINT; Schema: public; Owner: postgres
--

ALTER TABLE ONLY public.daemon_interfaced_subnets
    ADD CONSTRAINT daemon_interfaced_subnets_pkey PRIMARY KEY (daemon_id, subnet_id);


--
-- Name: daemons daemons_pkey; Type: CONSTRAINT; Schema: public; Owner: postgres
--

ALTER TABLE ONLY public.daemons
    ADD CONSTRAINT daemons_pkey PRIMARY KEY (id);


--
-- Name: discovery discovery_pkey; Type: CONSTRAINT; Schema: public; Owner: postgres
--

ALTER TABLE ONLY public.discovery
    ADD CONSTRAINT discovery_pkey PRIMARY KEY (id);


--
-- Name: discovery_subnets discovery_subnets_pkey; Type: CONSTRAINT; Schema: public; Owner: postgres
--

ALTER TABLE ONLY public.discovery_subnets
    ADD CONSTRAINT discovery_subnets_pkey PRIMARY KEY (discovery_id, subnet_id);


--
-- Name: discovery_warnings discovery_warnings_pkey; Type: CONSTRAINT; Schema: public; Owner: postgres
--

ALTER TABLE ONLY public.discovery_warnings
    ADD CONSTRAINT discovery_warnings_pkey PRIMARY KEY (id);


--
-- Name: entity_tags entity_tags_pkey; Type: CONSTRAINT; Schema: public; Owner: postgres
--

ALTER TABLE ONLY public.entity_tags
    ADD CONSTRAINT entity_tags_pkey PRIMARY KEY (id);


--
-- Name: dependency_members group_bindings_pkey; Type: CONSTRAINT; Schema: public; Owner: postgres
--

ALTER TABLE ONLY public.dependency_members
    ADD CONSTRAINT group_bindings_pkey PRIMARY KEY (id);


--
-- Name: dependencies groups_pkey; Type: CONSTRAINT; Schema: public; Owner: postgres
--

ALTER TABLE ONLY public.dependencies
    ADD CONSTRAINT groups_pkey PRIMARY KEY (id);


--
-- Name: host_credentials host_credentials_pkey; Type: CONSTRAINT; Schema: public; Owner: postgres
--

ALTER TABLE ONLY public.host_credentials
    ADD CONSTRAINT host_credentials_pkey PRIMARY KEY (host_id, credential_id);


--
-- Name: hosts hosts_pkey; Type: CONSTRAINT; Schema: public; Owner: postgres
--

ALTER TABLE ONLY public.hosts
    ADD CONSTRAINT hosts_pkey PRIMARY KEY (id);


--
-- Name: interface_neighbor_candidates interface_neighbor_candidates_pkey; Type: CONSTRAINT; Schema: public; Owner: postgres
--

ALTER TABLE ONLY public.interface_neighbor_candidates
    ADD CONSTRAINT interface_neighbor_candidates_pkey PRIMARY KEY (id);


--
-- Name: interface_neighbor_hosts interface_neighbor_hosts_pkey; Type: CONSTRAINT; Schema: public; Owner: postgres
--

ALTER TABLE ONLY public.interface_neighbor_hosts
    ADD CONSTRAINT interface_neighbor_hosts_pkey PRIMARY KEY (id);


--
-- Name: interface_neighbor_interfaces interface_neighbor_interfaces_pkey; Type: CONSTRAINT; Schema: public; Owner: postgres
--

ALTER TABLE ONLY public.interface_neighbor_interfaces
    ADD CONSTRAINT interface_neighbor_interfaces_pkey PRIMARY KEY (id);


--
-- Name: interfaces interfaces_pkey; Type: CONSTRAINT; Schema: public; Owner: postgres
--

ALTER TABLE ONLY public.interfaces
    ADD CONSTRAINT interfaces_pkey PRIMARY KEY (id);


--
-- Name: invites invites_pkey; Type: CONSTRAINT; Schema: public; Owner: postgres
--

ALTER TABLE ONLY public.invites
    ADD CONSTRAINT invites_pkey PRIMARY KEY (id);


--
-- Name: ip_addresses ip_addresses_pkey; Type: CONSTRAINT; Schema: public; Owner: postgres
--

ALTER TABLE ONLY public.ip_addresses
    ADD CONSTRAINT ip_addresses_pkey PRIMARY KEY (id);


--
-- Name: servers license_instances_pkey; Type: CONSTRAINT; Schema: public; Owner: postgres
--

ALTER TABLE ONLY public.servers
    ADD CONSTRAINT license_instances_pkey PRIMARY KEY (id);


--
-- Name: organizations organizations_pkey; Type: CONSTRAINT; Schema: public; Owner: postgres
--

ALTER TABLE ONLY public.organizations
    ADD CONSTRAINT organizations_pkey PRIMARY KEY (id);


--
-- Name: ports ports_pkey; Type: CONSTRAINT; Schema: public; Owner: postgres
--

ALTER TABLE ONLY public.ports
    ADD CONSTRAINT ports_pkey PRIMARY KEY (id);


--
-- Name: release_announcements release_announcements_pkey; Type: CONSTRAINT; Schema: public; Owner: postgres
--

ALTER TABLE ONLY public.release_announcements
    ADD CONSTRAINT release_announcements_pkey PRIMARY KEY (id);


--
-- Name: server_instance server_instance_pkey; Type: CONSTRAINT; Schema: public; Owner: postgres
--

ALTER TABLE ONLY public.server_instance
    ADD CONSTRAINT server_instance_pkey PRIMARY KEY (id);


--
-- Name: services services_pkey; Type: CONSTRAINT; Schema: public; Owner: postgres
--

ALTER TABLE ONLY public.services
    ADD CONSTRAINT services_pkey PRIMARY KEY (id);


--
-- Name: shares shares_pkey; Type: CONSTRAINT; Schema: public; Owner: postgres
--

ALTER TABLE ONLY public.shares
    ADD CONSTRAINT shares_pkey PRIMARY KEY (id);


--
-- Name: site_assignments site_assignments_pkey; Type: CONSTRAINT; Schema: public; Owner: postgres
--

ALTER TABLE ONLY public.site_assignments
    ADD CONSTRAINT site_assignments_pkey PRIMARY KEY (id);


--
-- Name: site_credentials site_credentials_pkey; Type: CONSTRAINT; Schema: public; Owner: postgres
--

ALTER TABLE ONLY public.site_credentials
    ADD CONSTRAINT site_credentials_pkey PRIMARY KEY (site_id, credential_id);


--
-- Name: sites sites_pkey; Type: CONSTRAINT; Schema: public; Owner: postgres
--

ALTER TABLE ONLY public.sites
    ADD CONSTRAINT sites_pkey PRIMARY KEY (id);


--
-- Name: snapshots snapshots_pkey; Type: CONSTRAINT; Schema: public; Owner: postgres
--

ALTER TABLE ONLY public.snapshots
    ADD CONSTRAINT snapshots_pkey PRIMARY KEY (id);


--
-- Name: subnet_vlans subnet_vlans_pkey; Type: CONSTRAINT; Schema: public; Owner: postgres
--

ALTER TABLE ONLY public.subnet_vlans
    ADD CONSTRAINT subnet_vlans_pkey PRIMARY KEY (id);


--
-- Name: subnets subnets_pkey; Type: CONSTRAINT; Schema: public; Owner: postgres
--

ALTER TABLE ONLY public.subnets
    ADD CONSTRAINT subnets_pkey PRIMARY KEY (id);


--
-- Name: tag_groups tag_groups_pkey; Type: CONSTRAINT; Schema: public; Owner: postgres
--

ALTER TABLE ONLY public.tag_groups
    ADD CONSTRAINT tag_groups_pkey PRIMARY KEY (id);


--
-- Name: tags tags_pkey; Type: CONSTRAINT; Schema: public; Owner: postgres
--

ALTER TABLE ONLY public.tags
    ADD CONSTRAINT tags_pkey PRIMARY KEY (id);


--
-- Name: terms_acceptances terms_acceptances_pkey; Type: CONSTRAINT; Schema: public; Owner: postgres
--

ALTER TABLE ONLY public.terms_acceptances
    ADD CONSTRAINT terms_acceptances_pkey PRIMARY KEY (id);


--
-- Name: topologies topologies_pkey; Type: CONSTRAINT; Schema: public; Owner: postgres
--

ALTER TABLE ONLY public.topologies
    ADD CONSTRAINT topologies_pkey PRIMARY KEY (id);


--
-- Name: user_api_keys user_api_keys_key_key; Type: CONSTRAINT; Schema: public; Owner: postgres
--

ALTER TABLE ONLY public.user_api_keys
    ADD CONSTRAINT user_api_keys_key_key UNIQUE (key);


--
-- Name: user_api_keys user_api_keys_pkey; Type: CONSTRAINT; Schema: public; Owner: postgres
--

ALTER TABLE ONLY public.user_api_keys
    ADD CONSTRAINT user_api_keys_pkey PRIMARY KEY (id);


--
-- Name: users users_pkey; Type: CONSTRAINT; Schema: public; Owner: postgres
--

ALTER TABLE ONLY public.users
    ADD CONSTRAINT users_pkey PRIMARY KEY (id);


--
-- Name: vlans vlans_pkey; Type: CONSTRAINT; Schema: public; Owner: postgres
--

ALTER TABLE ONLY public.vlans
    ADD CONSTRAINT vlans_pkey PRIMARY KEY (id);


--
-- Name: session session_pkey; Type: CONSTRAINT; Schema: tower_sessions; Owner: postgres
--

ALTER TABLE ONLY tower_sessions.session
    ADD CONSTRAINT session_pkey PRIMARY KEY (id);


--
-- Name: idx_api_keys_daemon_id; Type: INDEX; Schema: public; Owner: postgres
--

CREATE UNIQUE INDEX idx_api_keys_daemon_id ON public.api_keys USING btree (daemon_id) WHERE (daemon_id IS NOT NULL);


--
-- Name: idx_api_keys_key; Type: INDEX; Schema: public; Owner: postgres
--

CREATE INDEX idx_api_keys_key ON public.api_keys USING btree (key);


--
-- Name: idx_api_keys_site; Type: INDEX; Schema: public; Owner: postgres
--

CREATE INDEX idx_api_keys_site ON public.api_keys USING btree (site_id);


--
-- Name: idx_bindings_as_of; Type: INDEX; Schema: public; Owner: postgres
--

CREATE INDEX idx_bindings_as_of ON public.bindings USING btree (site_id, valid_from, valid_to);


--
-- Name: idx_bindings_ip_address; Type: INDEX; Schema: public; Owner: postgres
--

CREATE INDEX idx_bindings_ip_address ON public.bindings USING btree (ip_address_id);


--
-- Name: idx_bindings_lineage; Type: INDEX; Schema: public; Owner: postgres
--

CREATE INDEX idx_bindings_lineage ON public.bindings USING btree (lineage_id) WHERE (valid_to IS NOT NULL);


--
-- Name: idx_bindings_live; Type: INDEX; Schema: public; Owner: postgres
--

CREATE INDEX idx_bindings_live ON public.bindings USING btree (site_id) WHERE (valid_to IS NULL);


--
-- Name: idx_bindings_port; Type: INDEX; Schema: public; Owner: postgres
--

CREATE INDEX idx_bindings_port ON public.bindings USING btree (port_id);


--
-- Name: idx_bindings_service; Type: INDEX; Schema: public; Owner: postgres
--

CREATE INDEX idx_bindings_service ON public.bindings USING btree (service_id);


--
-- Name: idx_bindings_site; Type: INDEX; Schema: public; Owner: postgres
--

CREATE INDEX idx_bindings_site ON public.bindings USING btree (site_id);


--
-- Name: idx_bindings_snapshot_id; Type: INDEX; Schema: public; Owner: postgres
--

CREATE INDEX idx_bindings_snapshot_id ON public.bindings USING btree (snapshot_id) WHERE (snapshot_id IS NOT NULL);


--
-- Name: idx_credentials_login_credential_id; Type: INDEX; Schema: public; Owner: postgres
--

CREATE INDEX idx_credentials_login_credential_id ON public.credentials USING btree (login_credential_id);


--
-- Name: idx_credentials_org; Type: INDEX; Schema: public; Owner: postgres
--

CREATE INDEX idx_credentials_org ON public.credentials USING btree (organization_id);


--
-- Name: idx_credentials_type; Type: INDEX; Schema: public; Owner: postgres
--

CREATE INDEX idx_credentials_type ON public.credentials USING btree (((credential_type ->> 'type'::text)));


--
-- Name: idx_daemon_host_id; Type: INDEX; Schema: public; Owner: postgres
--

CREATE INDEX idx_daemon_host_id ON public.daemons USING btree (host_id);


--
-- Name: idx_daemon_interfaced_subnets_subnet_id; Type: INDEX; Schema: public; Owner: postgres
--

CREATE INDEX idx_daemon_interfaced_subnets_subnet_id ON public.daemon_interfaced_subnets USING btree (subnet_id);


--
-- Name: idx_daemons_api_key; Type: INDEX; Schema: public; Owner: postgres
--

CREATE INDEX idx_daemons_api_key ON public.daemons USING btree (api_key_id) WHERE (api_key_id IS NOT NULL);


--
-- Name: idx_daemons_site; Type: INDEX; Schema: public; Owner: postgres
--

CREATE INDEX idx_daemons_site ON public.daemons USING btree (site_id);


--
-- Name: idx_dependencies_as_of; Type: INDEX; Schema: public; Owner: postgres
--

CREATE INDEX idx_dependencies_as_of ON public.dependencies USING btree (site_id, valid_from, valid_to);


--
-- Name: idx_dependencies_lineage; Type: INDEX; Schema: public; Owner: postgres
--

CREATE INDEX idx_dependencies_lineage ON public.dependencies USING btree (lineage_id) WHERE (valid_to IS NOT NULL);


--
-- Name: idx_dependencies_live; Type: INDEX; Schema: public; Owner: postgres
--

CREATE INDEX idx_dependencies_live ON public.dependencies USING btree (site_id) WHERE (valid_to IS NULL);


--
-- Name: idx_dependencies_site; Type: INDEX; Schema: public; Owner: postgres
--

CREATE INDEX idx_dependencies_site ON public.dependencies USING btree (site_id);


--
-- Name: idx_dependencies_snapshot_id; Type: INDEX; Schema: public; Owner: postgres
--

CREATE INDEX idx_dependencies_snapshot_id ON public.dependencies USING btree (snapshot_id) WHERE (snapshot_id IS NOT NULL);


--
-- Name: idx_dependency_members_as_of; Type: INDEX; Schema: public; Owner: postgres
--

CREATE INDEX idx_dependency_members_as_of ON public.dependency_members USING btree (dependency_id, valid_from, valid_to);


--
-- Name: idx_dependency_members_binding; Type: INDEX; Schema: public; Owner: postgres
--

CREATE INDEX idx_dependency_members_binding ON public.dependency_members USING btree (binding_id) WHERE (binding_id IS NOT NULL);


--
-- Name: idx_dependency_members_dependency; Type: INDEX; Schema: public; Owner: postgres
--

CREATE INDEX idx_dependency_members_dependency ON public.dependency_members USING btree (dependency_id);


--
-- Name: idx_dependency_members_lineage; Type: INDEX; Schema: public; Owner: postgres
--

CREATE INDEX idx_dependency_members_lineage ON public.dependency_members USING btree (lineage_id) WHERE (valid_to IS NOT NULL);


--
-- Name: idx_dependency_members_live; Type: INDEX; Schema: public; Owner: postgres
--

CREATE INDEX idx_dependency_members_live ON public.dependency_members USING btree (dependency_id) WHERE (valid_to IS NULL);


--
-- Name: idx_dependency_members_service; Type: INDEX; Schema: public; Owner: postgres
--

CREATE INDEX idx_dependency_members_service ON public.dependency_members USING btree (service_id);


--
-- Name: idx_dependency_members_snapshot_id; Type: INDEX; Schema: public; Owner: postgres
--

CREATE INDEX idx_dependency_members_snapshot_id ON public.dependency_members USING btree (snapshot_id) WHERE (snapshot_id IS NOT NULL);


--
-- Name: idx_dependency_members_unique_live; Type: INDEX; Schema: public; Owner: postgres
--

CREATE UNIQUE INDEX idx_dependency_members_unique_live ON public.dependency_members USING btree (dependency_id, service_id) WHERE (valid_to IS NULL);


--
-- Name: idx_discovery_daemon; Type: INDEX; Schema: public; Owner: postgres
--

CREATE INDEX idx_discovery_daemon ON public.discovery USING btree (daemon_id);


--
-- Name: idx_discovery_site; Type: INDEX; Schema: public; Owner: postgres
--

CREATE INDEX idx_discovery_site ON public.discovery USING btree (site_id);


--
-- Name: idx_discovery_subnets_subnet_id; Type: INDEX; Schema: public; Owner: postgres
--

CREATE INDEX idx_discovery_subnets_subnet_id ON public.discovery_subnets USING btree (subnet_id);


--
-- Name: idx_discovery_warnings_credential; Type: INDEX; Schema: public; Owner: postgres
--

CREATE INDEX idx_discovery_warnings_credential ON public.discovery_warnings USING btree (credential_id) WHERE (credential_id IS NOT NULL);


--
-- Name: idx_discovery_warnings_discovery; Type: INDEX; Schema: public; Owner: postgres
--

CREATE INDEX idx_discovery_warnings_discovery ON public.discovery_warnings USING btree (discovery_id);


--
-- Name: idx_discovery_warnings_host; Type: INDEX; Schema: public; Owner: postgres
--

CREATE INDEX idx_discovery_warnings_host ON public.discovery_warnings USING btree (host_id) WHERE (host_id IS NOT NULL);


--
-- Name: idx_discovery_warnings_remote_host; Type: INDEX; Schema: public; Owner: postgres
--

CREATE INDEX idx_discovery_warnings_remote_host ON public.discovery_warnings USING btree (remote_host_id) WHERE (remote_host_id IS NOT NULL);


--
-- Name: idx_discovery_warnings_site; Type: INDEX; Schema: public; Owner: postgres
--

CREATE INDEX idx_discovery_warnings_site ON public.discovery_warnings USING btree (site_id);


--
-- Name: idx_discovery_warnings_subnet; Type: INDEX; Schema: public; Owner: postgres
--

CREATE INDEX idx_discovery_warnings_subnet ON public.discovery_warnings USING btree (subnet_id) WHERE (subnet_id IS NOT NULL);


--
-- Name: idx_entity_tags_as_of; Type: INDEX; Schema: public; Owner: postgres
--

CREATE INDEX idx_entity_tags_as_of ON public.entity_tags USING btree (entity_id, entity_type, valid_from, valid_to);


--
-- Name: idx_entity_tags_entity; Type: INDEX; Schema: public; Owner: postgres
--

CREATE INDEX idx_entity_tags_entity ON public.entity_tags USING btree (entity_id, entity_type);


--
-- Name: idx_entity_tags_lineage; Type: INDEX; Schema: public; Owner: postgres
--

CREATE INDEX idx_entity_tags_lineage ON public.entity_tags USING btree (lineage_id) WHERE (valid_to IS NOT NULL);


--
-- Name: idx_entity_tags_live; Type: INDEX; Schema: public; Owner: postgres
--

CREATE INDEX idx_entity_tags_live ON public.entity_tags USING btree (entity_id, entity_type) WHERE (valid_to IS NULL);


--
-- Name: idx_entity_tags_snapshot_id; Type: INDEX; Schema: public; Owner: postgres
--

CREATE INDEX idx_entity_tags_snapshot_id ON public.entity_tags USING btree (snapshot_id) WHERE (snapshot_id IS NOT NULL);


--
-- Name: idx_entity_tags_tag_id; Type: INDEX; Schema: public; Owner: postgres
--

CREATE INDEX idx_entity_tags_tag_id ON public.entity_tags USING btree (tag_id);


--
-- Name: idx_entity_tags_unique_live; Type: INDEX; Schema: public; Owner: postgres
--

CREATE UNIQUE INDEX idx_entity_tags_unique_live ON public.entity_tags USING btree (entity_id, entity_type, tag_id) WHERE (valid_to IS NULL);


--
-- Name: idx_hosts_as_of; Type: INDEX; Schema: public; Owner: postgres
--

CREATE INDEX idx_hosts_as_of ON public.hosts USING btree (site_id, valid_from, valid_to);


--
-- Name: idx_hosts_chassis_id; Type: INDEX; Schema: public; Owner: postgres
--

CREATE INDEX idx_hosts_chassis_id ON public.hosts USING btree (chassis_id);


--
-- Name: idx_hosts_lineage; Type: INDEX; Schema: public; Owner: postgres
--

CREATE INDEX idx_hosts_lineage ON public.hosts USING btree (lineage_id) WHERE (valid_to IS NOT NULL);


--
-- Name: idx_hosts_live; Type: INDEX; Schema: public; Owner: postgres
--

CREATE INDEX idx_hosts_live ON public.hosts USING btree (site_id) WHERE (valid_to IS NULL);


--
-- Name: idx_hosts_site; Type: INDEX; Schema: public; Owner: postgres
--

CREATE INDEX idx_hosts_site ON public.hosts USING btree (site_id);


--
-- Name: idx_hosts_snapshot_id; Type: INDEX; Schema: public; Owner: postgres
--

CREATE INDEX idx_hosts_snapshot_id ON public.hosts USING btree (snapshot_id) WHERE (snapshot_id IS NOT NULL);


--
-- Name: idx_hosts_virtualization_interface_id; Type: INDEX; Schema: public; Owner: postgres
--

CREATE INDEX idx_hosts_virtualization_interface_id ON public.hosts USING btree (virtualization_interface_id) WHERE (virtualization_interface_id IS NOT NULL);


--
-- Name: idx_hosts_virtualization_service_id; Type: INDEX; Schema: public; Owner: postgres
--

CREATE INDEX idx_hosts_virtualization_service_id ON public.hosts USING btree (virtualization_service_id) WHERE (virtualization_service_id IS NOT NULL);


--
-- Name: idx_interface_neighbor_candidates_interface; Type: INDEX; Schema: public; Owner: postgres
--

CREATE INDEX idx_interface_neighbor_candidates_interface ON public.interface_neighbor_candidates USING btree (interface_id);


--
-- Name: idx_interface_neighbor_candidates_site; Type: INDEX; Schema: public; Owner: postgres
--

CREATE INDEX idx_interface_neighbor_candidates_site ON public.interface_neighbor_candidates USING btree (site_id);


--
-- Name: idx_interface_neighbor_hosts_as_of; Type: INDEX; Schema: public; Owner: postgres
--

CREATE INDEX idx_interface_neighbor_hosts_as_of ON public.interface_neighbor_hosts USING btree (site_id, valid_from, valid_to);


--
-- Name: idx_interface_neighbor_hosts_lineage; Type: INDEX; Schema: public; Owner: postgres
--

CREATE INDEX idx_interface_neighbor_hosts_lineage ON public.interface_neighbor_hosts USING btree (lineage_id) WHERE (valid_to IS NOT NULL);


--
-- Name: idx_interface_neighbor_hosts_live; Type: INDEX; Schema: public; Owner: postgres
--

CREATE INDEX idx_interface_neighbor_hosts_live ON public.interface_neighbor_hosts USING btree (site_id) WHERE (valid_to IS NULL);


--
-- Name: idx_interface_neighbor_hosts_natural_key; Type: INDEX; Schema: public; Owner: postgres
--

CREATE UNIQUE INDEX idx_interface_neighbor_hosts_natural_key ON public.interface_neighbor_hosts USING btree (interface_id, neighbor_host_id) WHERE (valid_to IS NULL);


--
-- Name: idx_interface_neighbor_hosts_neighbor; Type: INDEX; Schema: public; Owner: postgres
--

CREATE INDEX idx_interface_neighbor_hosts_neighbor ON public.interface_neighbor_hosts USING btree (neighbor_host_id);


--
-- Name: idx_interface_neighbor_hosts_snapshot_id; Type: INDEX; Schema: public; Owner: postgres
--

CREATE INDEX idx_interface_neighbor_hosts_snapshot_id ON public.interface_neighbor_hosts USING btree (snapshot_id) WHERE (snapshot_id IS NOT NULL);


--
-- Name: idx_interface_neighbor_interfaces_as_of; Type: INDEX; Schema: public; Owner: postgres
--

CREATE INDEX idx_interface_neighbor_interfaces_as_of ON public.interface_neighbor_interfaces USING btree (site_id, valid_from, valid_to);


--
-- Name: idx_interface_neighbor_interfaces_lineage; Type: INDEX; Schema: public; Owner: postgres
--

CREATE INDEX idx_interface_neighbor_interfaces_lineage ON public.interface_neighbor_interfaces USING btree (lineage_id) WHERE (valid_to IS NOT NULL);


--
-- Name: idx_interface_neighbor_interfaces_live; Type: INDEX; Schema: public; Owner: postgres
--

CREATE INDEX idx_interface_neighbor_interfaces_live ON public.interface_neighbor_interfaces USING btree (site_id) WHERE (valid_to IS NULL);


--
-- Name: idx_interface_neighbor_interfaces_natural_key; Type: INDEX; Schema: public; Owner: postgres
--

CREATE UNIQUE INDEX idx_interface_neighbor_interfaces_natural_key ON public.interface_neighbor_interfaces USING btree (interface_id, neighbor_interface_id) WHERE (valid_to IS NULL);


--
-- Name: idx_interface_neighbor_interfaces_neighbor; Type: INDEX; Schema: public; Owner: postgres
--

CREATE INDEX idx_interface_neighbor_interfaces_neighbor ON public.interface_neighbor_interfaces USING btree (neighbor_interface_id);


--
-- Name: idx_interface_neighbor_interfaces_snapshot_id; Type: INDEX; Schema: public; Owner: postgres
--

CREATE INDEX idx_interface_neighbor_interfaces_snapshot_id ON public.interface_neighbor_interfaces USING btree (snapshot_id) WHERE (snapshot_id IS NOT NULL);


--
-- Name: idx_interfaces_as_of; Type: INDEX; Schema: public; Owner: postgres
--

CREATE INDEX idx_interfaces_as_of ON public.interfaces USING btree (site_id, valid_from, valid_to);


--
-- Name: idx_interfaces_host; Type: INDEX; Schema: public; Owner: postgres
--

CREATE INDEX idx_interfaces_host ON public.interfaces USING btree (host_id);


--
-- Name: idx_interfaces_host_if_index; Type: INDEX; Schema: public; Owner: postgres
--

CREATE INDEX idx_interfaces_host_if_index ON public.interfaces USING btree (host_id, if_index);


--
-- Name: idx_interfaces_host_name_live; Type: INDEX; Schema: public; Owner: postgres
--

CREATE UNIQUE INDEX idx_interfaces_host_name_live ON public.interfaces USING btree (host_id, if_name) WHERE ((if_name IS NOT NULL) AND (valid_to IS NULL));


--
-- Name: idx_interfaces_ip_address; Type: INDEX; Schema: public; Owner: postgres
--

CREATE INDEX idx_interfaces_ip_address ON public.interfaces USING btree (ip_address_id);


--
-- Name: idx_interfaces_lineage; Type: INDEX; Schema: public; Owner: postgres
--

CREATE INDEX idx_interfaces_lineage ON public.interfaces USING btree (lineage_id) WHERE (valid_to IS NOT NULL);


--
-- Name: idx_interfaces_live; Type: INDEX; Schema: public; Owner: postgres
--

CREATE INDEX idx_interfaces_live ON public.interfaces USING btree (site_id) WHERE (valid_to IS NULL);


--
-- Name: idx_interfaces_mac_address; Type: INDEX; Schema: public; Owner: postgres
--

CREATE INDEX idx_interfaces_mac_address ON public.interfaces USING btree (mac_address);


--
-- Name: idx_interfaces_site; Type: INDEX; Schema: public; Owner: postgres
--

CREATE INDEX idx_interfaces_site ON public.interfaces USING btree (site_id);


--
-- Name: idx_interfaces_snapshot_id; Type: INDEX; Schema: public; Owner: postgres
--

CREATE INDEX idx_interfaces_snapshot_id ON public.interfaces USING btree (snapshot_id) WHERE (snapshot_id IS NOT NULL);


--
-- Name: idx_invites_expires_at; Type: INDEX; Schema: public; Owner: postgres
--

CREATE INDEX idx_invites_expires_at ON public.invites USING btree (expires_at);


--
-- Name: idx_invites_organization; Type: INDEX; Schema: public; Owner: postgres
--

CREATE INDEX idx_invites_organization ON public.invites USING btree (organization_id);


--
-- Name: idx_ip_addresses_as_of; Type: INDEX; Schema: public; Owner: postgres
--

CREATE INDEX idx_ip_addresses_as_of ON public.ip_addresses USING btree (site_id, valid_from, valid_to);


--
-- Name: idx_ip_addresses_host; Type: INDEX; Schema: public; Owner: postgres
--

CREATE INDEX idx_ip_addresses_host ON public.ip_addresses USING btree (host_id);


--
-- Name: idx_ip_addresses_host_mac; Type: INDEX; Schema: public; Owner: postgres
--

CREATE INDEX idx_ip_addresses_host_mac ON public.ip_addresses USING btree (host_id, mac_address) WHERE (mac_address IS NOT NULL);


--
-- Name: idx_ip_addresses_lineage; Type: INDEX; Schema: public; Owner: postgres
--

CREATE INDEX idx_ip_addresses_lineage ON public.ip_addresses USING btree (lineage_id) WHERE (valid_to IS NOT NULL);


--
-- Name: idx_ip_addresses_live; Type: INDEX; Schema: public; Owner: postgres
--

CREATE INDEX idx_ip_addresses_live ON public.ip_addresses USING btree (site_id) WHERE (valid_to IS NULL);


--
-- Name: idx_ip_addresses_site; Type: INDEX; Schema: public; Owner: postgres
--

CREATE INDEX idx_ip_addresses_site ON public.ip_addresses USING btree (site_id);


--
-- Name: idx_ip_addresses_site_mac; Type: INDEX; Schema: public; Owner: postgres
--

CREATE INDEX idx_ip_addresses_site_mac ON public.ip_addresses USING btree (site_id, mac_address) WHERE (mac_address IS NOT NULL);


--
-- Name: idx_ip_addresses_snapshot_id; Type: INDEX; Schema: public; Owner: postgres
--

CREATE INDEX idx_ip_addresses_snapshot_id ON public.ip_addresses USING btree (snapshot_id) WHERE (snapshot_id IS NOT NULL);


--
-- Name: idx_ip_addresses_subnet; Type: INDEX; Schema: public; Owner: postgres
--

CREATE INDEX idx_ip_addresses_subnet ON public.ip_addresses USING btree (subnet_id);


--
-- Name: idx_ip_addresses_unique_live; Type: INDEX; Schema: public; Owner: postgres
--

CREATE UNIQUE INDEX idx_ip_addresses_unique_live ON public.ip_addresses USING btree (host_id, subnet_id, ip_address) WHERE (valid_to IS NULL);


--
-- Name: idx_organizations_stripe_customer; Type: INDEX; Schema: public; Owner: postgres
--

CREATE INDEX idx_organizations_stripe_customer ON public.organizations USING btree (stripe_customer_id);


--
-- Name: idx_ports_as_of; Type: INDEX; Schema: public; Owner: postgres
--

CREATE INDEX idx_ports_as_of ON public.ports USING btree (site_id, valid_from, valid_to);


--
-- Name: idx_ports_host; Type: INDEX; Schema: public; Owner: postgres
--

CREATE INDEX idx_ports_host ON public.ports USING btree (host_id);


--
-- Name: idx_ports_lineage; Type: INDEX; Schema: public; Owner: postgres
--

CREATE INDEX idx_ports_lineage ON public.ports USING btree (lineage_id) WHERE (valid_to IS NOT NULL);


--
-- Name: idx_ports_live; Type: INDEX; Schema: public; Owner: postgres
--

CREATE INDEX idx_ports_live ON public.ports USING btree (site_id) WHERE (valid_to IS NULL);


--
-- Name: idx_ports_number; Type: INDEX; Schema: public; Owner: postgres
--

CREATE INDEX idx_ports_number ON public.ports USING btree (port_number);


--
-- Name: idx_ports_site; Type: INDEX; Schema: public; Owner: postgres
--

CREATE INDEX idx_ports_site ON public.ports USING btree (site_id);


--
-- Name: idx_ports_snapshot_id; Type: INDEX; Schema: public; Owner: postgres
--

CREATE INDEX idx_ports_snapshot_id ON public.ports USING btree (snapshot_id) WHERE (snapshot_id IS NOT NULL);


--
-- Name: idx_ports_unique_live; Type: INDEX; Schema: public; Owner: postgres
--

CREATE UNIQUE INDEX idx_ports_unique_live ON public.ports USING btree (host_id, port_number, protocol) WHERE (valid_to IS NULL);


--
-- Name: idx_release_announcements_version; Type: INDEX; Schema: public; Owner: postgres
--

CREATE UNIQUE INDEX idx_release_announcements_version ON public.release_announcements USING btree (version);


--
-- Name: idx_servers_one_installing_per_class; Type: INDEX; Schema: public; Owner: postgres
--

CREATE UNIQUE INDEX idx_servers_one_installing_per_class ON public.servers USING btree (organization_id, non_production) WHERE ((first_seen_at IS NULL) AND (key_type = 'online'::text));


--
-- Name: idx_servers_organization; Type: INDEX; Schema: public; Owner: postgres
--

CREATE INDEX idx_servers_organization ON public.servers USING btree (organization_id);


--
-- Name: idx_services_as_of; Type: INDEX; Schema: public; Owner: postgres
--

CREATE INDEX idx_services_as_of ON public.services USING btree (site_id, valid_from, valid_to);


--
-- Name: idx_services_host_id; Type: INDEX; Schema: public; Owner: postgres
--

CREATE INDEX idx_services_host_id ON public.services USING btree (host_id);


--
-- Name: idx_services_host_position; Type: INDEX; Schema: public; Owner: postgres
--

CREATE INDEX idx_services_host_position ON public.services USING btree (host_id, "position");


--
-- Name: idx_services_lineage; Type: INDEX; Schema: public; Owner: postgres
--

CREATE INDEX idx_services_lineage ON public.services USING btree (lineage_id) WHERE (valid_to IS NOT NULL);


--
-- Name: idx_services_live; Type: INDEX; Schema: public; Owner: postgres
--

CREATE INDEX idx_services_live ON public.services USING btree (site_id) WHERE (valid_to IS NULL);


--
-- Name: idx_services_site; Type: INDEX; Schema: public; Owner: postgres
--

CREATE INDEX idx_services_site ON public.services USING btree (site_id);


--
-- Name: idx_services_snapshot_id; Type: INDEX; Schema: public; Owner: postgres
--

CREATE INDEX idx_services_snapshot_id ON public.services USING btree (snapshot_id) WHERE (snapshot_id IS NOT NULL);


--
-- Name: idx_services_virtualization_service_id; Type: INDEX; Schema: public; Owner: postgres
--

CREATE INDEX idx_services_virtualization_service_id ON public.services USING btree (virtualization_service_id) WHERE (virtualization_service_id IS NOT NULL);


--
-- Name: idx_shares_enabled; Type: INDEX; Schema: public; Owner: postgres
--

CREATE INDEX idx_shares_enabled ON public.shares USING btree (is_enabled) WHERE (is_enabled = true);


--
-- Name: idx_shares_site; Type: INDEX; Schema: public; Owner: postgres
--

CREATE INDEX idx_shares_site ON public.shares USING btree (site_id);


--
-- Name: idx_shares_topology; Type: INDEX; Schema: public; Owner: postgres
--

CREATE INDEX idx_shares_topology ON public.shares USING btree (topology_id);


--
-- Name: idx_sites_owner_organization; Type: INDEX; Schema: public; Owner: postgres
--

CREATE INDEX idx_sites_owner_organization ON public.sites USING btree (organization_id);


--
-- Name: idx_snapshots_site_taken_at; Type: INDEX; Schema: public; Owner: postgres
--

CREATE INDEX idx_snapshots_site_taken_at ON public.snapshots USING btree (site_id, taken_at DESC);


--
-- Name: idx_subnet_vlans_as_of; Type: INDEX; Schema: public; Owner: postgres
--

CREATE INDEX idx_subnet_vlans_as_of ON public.subnet_vlans USING btree (subnet_id, valid_from, valid_to);


--
-- Name: idx_subnet_vlans_lineage; Type: INDEX; Schema: public; Owner: postgres
--

CREATE INDEX idx_subnet_vlans_lineage ON public.subnet_vlans USING btree (lineage_id) WHERE (valid_to IS NOT NULL);


--
-- Name: idx_subnet_vlans_live; Type: INDEX; Schema: public; Owner: postgres
--

CREATE INDEX idx_subnet_vlans_live ON public.subnet_vlans USING btree (subnet_id) WHERE (valid_to IS NULL);


--
-- Name: idx_subnet_vlans_snapshot_id; Type: INDEX; Schema: public; Owner: postgres
--

CREATE INDEX idx_subnet_vlans_snapshot_id ON public.subnet_vlans USING btree (snapshot_id) WHERE (snapshot_id IS NOT NULL);


--
-- Name: idx_subnet_vlans_subnet; Type: INDEX; Schema: public; Owner: postgres
--

CREATE INDEX idx_subnet_vlans_subnet ON public.subnet_vlans USING btree (subnet_id);


--
-- Name: idx_subnet_vlans_unique_live; Type: INDEX; Schema: public; Owner: postgres
--

CREATE UNIQUE INDEX idx_subnet_vlans_unique_live ON public.subnet_vlans USING btree (subnet_id, vlan_id) WHERE (valid_to IS NULL);


--
-- Name: idx_subnet_vlans_vlan; Type: INDEX; Schema: public; Owner: postgres
--

CREATE INDEX idx_subnet_vlans_vlan ON public.subnet_vlans USING btree (vlan_id);


--
-- Name: idx_subnets_as_of; Type: INDEX; Schema: public; Owner: postgres
--

CREATE INDEX idx_subnets_as_of ON public.subnets USING btree (site_id, valid_from, valid_to);


--
-- Name: idx_subnets_lineage; Type: INDEX; Schema: public; Owner: postgres
--

CREATE INDEX idx_subnets_lineage ON public.subnets USING btree (lineage_id) WHERE (valid_to IS NOT NULL);


--
-- Name: idx_subnets_live; Type: INDEX; Schema: public; Owner: postgres
--

CREATE INDEX idx_subnets_live ON public.subnets USING btree (site_id) WHERE (valid_to IS NULL);


--
-- Name: idx_subnets_site; Type: INDEX; Schema: public; Owner: postgres
--

CREATE INDEX idx_subnets_site ON public.subnets USING btree (site_id);


--
-- Name: idx_subnets_snapshot_id; Type: INDEX; Schema: public; Owner: postgres
--

CREATE INDEX idx_subnets_snapshot_id ON public.subnets USING btree (snapshot_id) WHERE (snapshot_id IS NOT NULL);


--
-- Name: idx_subnets_virtualization_service_id; Type: INDEX; Schema: public; Owner: postgres
--

CREATE INDEX idx_subnets_virtualization_service_id ON public.subnets USING btree (virtualization_service_id) WHERE (virtualization_service_id IS NOT NULL);


--
-- Name: idx_tag_groups_org_name; Type: INDEX; Schema: public; Owner: postgres
--

CREATE UNIQUE INDEX idx_tag_groups_org_name ON public.tag_groups USING btree (organization_id, name);


--
-- Name: idx_tag_groups_org_system; Type: INDEX; Schema: public; Owner: postgres
--

CREATE UNIQUE INDEX idx_tag_groups_org_system ON public.tag_groups USING btree (organization_id, group_type) WHERE (group_type <> 'Custom'::text);


--
-- Name: idx_tags_as_of; Type: INDEX; Schema: public; Owner: postgres
--

CREATE INDEX idx_tags_as_of ON public.tags USING btree (organization_id, valid_from, valid_to);


--
-- Name: idx_tags_lineage; Type: INDEX; Schema: public; Owner: postgres
--

CREATE INDEX idx_tags_lineage ON public.tags USING btree (lineage_id) WHERE (valid_to IS NOT NULL);


--
-- Name: idx_tags_live; Type: INDEX; Schema: public; Owner: postgres
--

CREATE INDEX idx_tags_live ON public.tags USING btree (organization_id) WHERE (valid_to IS NULL);


--
-- Name: idx_tags_org_name_live; Type: INDEX; Schema: public; Owner: postgres
--

CREATE UNIQUE INDEX idx_tags_org_name_live ON public.tags USING btree (organization_id, name) WHERE (valid_to IS NULL);


--
-- Name: idx_tags_organization; Type: INDEX; Schema: public; Owner: postgres
--

CREATE INDEX idx_tags_organization ON public.tags USING btree (organization_id);


--
-- Name: idx_tags_snapshot_id; Type: INDEX; Schema: public; Owner: postgres
--

CREATE INDEX idx_tags_snapshot_id ON public.tags USING btree (snapshot_id) WHERE (snapshot_id IS NOT NULL);


--
-- Name: idx_tags_tag_group_id; Type: INDEX; Schema: public; Owner: postgres
--

CREATE INDEX idx_tags_tag_group_id ON public.tags USING btree (tag_group_id);


--
-- Name: idx_terms_acceptances_organization_id; Type: INDEX; Schema: public; Owner: postgres
--

CREATE INDEX idx_terms_acceptances_organization_id ON public.terms_acceptances USING btree (organization_id);


--
-- Name: idx_terms_acceptances_user_deleted_at; Type: INDEX; Schema: public; Owner: postgres
--

CREATE INDEX idx_terms_acceptances_user_deleted_at ON public.terms_acceptances USING btree (user_deleted_at);


--
-- Name: idx_terms_acceptances_user_id; Type: INDEX; Schema: public; Owner: postgres
--

CREATE INDEX idx_terms_acceptances_user_id ON public.terms_acceptances USING btree (user_id);


--
-- Name: idx_topologies_site; Type: INDEX; Schema: public; Owner: postgres
--

CREATE INDEX idx_topologies_site ON public.topologies USING btree (site_id);


--
-- Name: idx_user_api_keys_key; Type: INDEX; Schema: public; Owner: postgres
--

CREATE INDEX idx_user_api_keys_key ON public.user_api_keys USING btree (key);


--
-- Name: idx_user_api_keys_org; Type: INDEX; Schema: public; Owner: postgres
--

CREATE INDEX idx_user_api_keys_org ON public.user_api_keys USING btree (organization_id);


--
-- Name: idx_user_api_keys_user; Type: INDEX; Schema: public; Owner: postgres
--

CREATE INDEX idx_user_api_keys_user ON public.user_api_keys USING btree (user_id);


--
-- Name: idx_users_email_lower; Type: INDEX; Schema: public; Owner: postgres
--

CREATE UNIQUE INDEX idx_users_email_lower ON public.users USING btree (lower(email));


--
-- Name: idx_users_email_unsubscribe_token; Type: INDEX; Schema: public; Owner: postgres
--

CREATE UNIQUE INDEX idx_users_email_unsubscribe_token ON public.users USING btree (email_unsubscribe_token);


--
-- Name: idx_users_email_verification_token; Type: INDEX; Schema: public; Owner: postgres
--

CREATE INDEX idx_users_email_verification_token ON public.users USING btree (email_verification_token) WHERE (email_verification_token IS NOT NULL);


--
-- Name: idx_users_oidc_provider_subject; Type: INDEX; Schema: public; Owner: postgres
--

CREATE UNIQUE INDEX idx_users_oidc_provider_subject ON public.users USING btree (oidc_provider, oidc_subject) WHERE ((oidc_provider IS NOT NULL) AND (oidc_subject IS NOT NULL));


--
-- Name: idx_users_organization; Type: INDEX; Schema: public; Owner: postgres
--

CREATE INDEX idx_users_organization ON public.users USING btree (organization_id);


--
-- Name: idx_users_password_reset_token; Type: INDEX; Schema: public; Owner: postgres
--

CREATE INDEX idx_users_password_reset_token ON public.users USING btree (password_reset_token) WHERE (password_reset_token IS NOT NULL);


--
-- Name: idx_vlans_as_of; Type: INDEX; Schema: public; Owner: postgres
--

CREATE INDEX idx_vlans_as_of ON public.vlans USING btree (site_id, valid_from, valid_to);


--
-- Name: idx_vlans_lineage; Type: INDEX; Schema: public; Owner: postgres
--

CREATE INDEX idx_vlans_lineage ON public.vlans USING btree (lineage_id) WHERE (valid_to IS NOT NULL);


--
-- Name: idx_vlans_live; Type: INDEX; Schema: public; Owner: postgres
--

CREATE INDEX idx_vlans_live ON public.vlans USING btree (site_id) WHERE (valid_to IS NULL);


--
-- Name: idx_vlans_site; Type: INDEX; Schema: public; Owner: postgres
--

CREATE INDEX idx_vlans_site ON public.vlans USING btree (site_id);


--
-- Name: idx_vlans_site_number_live; Type: INDEX; Schema: public; Owner: postgres
--

CREATE UNIQUE INDEX idx_vlans_site_number_live ON public.vlans USING btree (site_id, vlan_number) WHERE (valid_to IS NULL);


--
-- Name: idx_vlans_snapshot_id; Type: INDEX; Schema: public; Owner: postgres
--

CREATE INDEX idx_vlans_snapshot_id ON public.vlans USING btree (snapshot_id) WHERE (snapshot_id IS NOT NULL);


--
-- Name: site_assignments_api_key_scope; Type: INDEX; Schema: public; Owner: postgres
--

CREATE UNIQUE INDEX site_assignments_api_key_scope ON public.site_assignments USING btree (api_key_id, COALESCE(site_id, '00000000-0000-0000-0000-000000000000'::uuid)) WHERE (api_key_id IS NOT NULL);


--
-- Name: site_assignments_invite_scope; Type: INDEX; Schema: public; Owner: postgres
--

CREATE UNIQUE INDEX site_assignments_invite_scope ON public.site_assignments USING btree (invite_id, COALESCE(site_id, '00000000-0000-0000-0000-000000000000'::uuid)) WHERE (invite_id IS NOT NULL);


--
-- Name: site_assignments_organization; Type: INDEX; Schema: public; Owner: postgres
--

CREATE INDEX site_assignments_organization ON public.site_assignments USING btree (organization_id);


--
-- Name: site_assignments_site; Type: INDEX; Schema: public; Owner: postgres
--

CREATE INDEX site_assignments_site ON public.site_assignments USING btree (site_id);


--
-- Name: site_assignments_user_scope; Type: INDEX; Schema: public; Owner: postgres
--

CREATE UNIQUE INDEX site_assignments_user_scope ON public.site_assignments USING btree (user_id, COALESCE(site_id, '00000000-0000-0000-0000-000000000000'::uuid)) WHERE (user_id IS NOT NULL);


--
-- Name: users reassign_daemons_before_user_delete; Type: TRIGGER; Schema: public; Owner: postgres
--

CREATE TRIGGER reassign_daemons_before_user_delete BEFORE DELETE ON public.users FOR EACH ROW EXECUTE FUNCTION public.reassign_daemons_on_user_delete();


--
-- Name: api_keys api_keys_daemon_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: postgres
--

ALTER TABLE ONLY public.api_keys
    ADD CONSTRAINT api_keys_daemon_id_fkey FOREIGN KEY (daemon_id) REFERENCES public.daemons(id) ON DELETE CASCADE;


--
-- Name: api_keys api_keys_site_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: postgres
--

ALTER TABLE ONLY public.api_keys
    ADD CONSTRAINT api_keys_site_id_fkey FOREIGN KEY (site_id) REFERENCES public.sites(id) ON DELETE CASCADE;


--
-- Name: bindings bindings_first_discovery_fk; Type: FK CONSTRAINT; Schema: public; Owner: postgres
--

ALTER TABLE ONLY public.bindings
    ADD CONSTRAINT bindings_first_discovery_fk FOREIGN KEY (first_discovery_id) REFERENCES public.discovery(id) ON DELETE SET NULL;


--
-- Name: bindings bindings_ip_address_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: postgres
--

ALTER TABLE ONLY public.bindings
    ADD CONSTRAINT bindings_ip_address_id_fkey FOREIGN KEY (ip_address_id) REFERENCES public.ip_addresses(id) ON DELETE CASCADE;


--
-- Name: bindings bindings_last_discovery_fk; Type: FK CONSTRAINT; Schema: public; Owner: postgres
--

ALTER TABLE ONLY public.bindings
    ADD CONSTRAINT bindings_last_discovery_fk FOREIGN KEY (last_discovery_id) REFERENCES public.discovery(id) ON DELETE SET NULL;


--
-- Name: bindings bindings_port_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: postgres
--

ALTER TABLE ONLY public.bindings
    ADD CONSTRAINT bindings_port_id_fkey FOREIGN KEY (port_id) REFERENCES public.ports(id) ON DELETE CASCADE;


--
-- Name: bindings bindings_service_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: postgres
--

ALTER TABLE ONLY public.bindings
    ADD CONSTRAINT bindings_service_id_fkey FOREIGN KEY (service_id) REFERENCES public.services(id) ON DELETE CASCADE;


--
-- Name: bindings bindings_site_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: postgres
--

ALTER TABLE ONLY public.bindings
    ADD CONSTRAINT bindings_site_id_fkey FOREIGN KEY (site_id) REFERENCES public.sites(id) ON DELETE CASCADE;


--
-- Name: bindings bindings_snapshot_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: postgres
--

ALTER TABLE ONLY public.bindings
    ADD CONSTRAINT bindings_snapshot_id_fkey FOREIGN KEY (snapshot_id) REFERENCES public.snapshots(id) ON DELETE CASCADE;


--
-- Name: credentials credentials_login_credential_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: postgres
--

ALTER TABLE ONLY public.credentials
    ADD CONSTRAINT credentials_login_credential_id_fkey FOREIGN KEY (login_credential_id) REFERENCES public.credentials(id);


--
-- Name: credentials credentials_organization_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: postgres
--

ALTER TABLE ONLY public.credentials
    ADD CONSTRAINT credentials_organization_id_fkey FOREIGN KEY (organization_id) REFERENCES public.organizations(id) ON DELETE CASCADE;


--
-- Name: daemon_interfaced_subnets daemon_interfaced_subnets_daemon_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: postgres
--

ALTER TABLE ONLY public.daemon_interfaced_subnets
    ADD CONSTRAINT daemon_interfaced_subnets_daemon_id_fkey FOREIGN KEY (daemon_id) REFERENCES public.daemons(id) ON DELETE CASCADE;


--
-- Name: daemon_interfaced_subnets daemon_interfaced_subnets_subnet_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: postgres
--

ALTER TABLE ONLY public.daemon_interfaced_subnets
    ADD CONSTRAINT daemon_interfaced_subnets_subnet_id_fkey FOREIGN KEY (subnet_id) REFERENCES public.subnets(id) ON DELETE CASCADE;


--
-- Name: daemons daemons_api_key_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: postgres
--

ALTER TABLE ONLY public.daemons
    ADD CONSTRAINT daemons_api_key_id_fkey FOREIGN KEY (api_key_id) REFERENCES public.api_keys(id) ON DELETE SET NULL;


--
-- Name: daemons daemons_site_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: postgres
--

ALTER TABLE ONLY public.daemons
    ADD CONSTRAINT daemons_site_id_fkey FOREIGN KEY (site_id) REFERENCES public.sites(id) ON DELETE CASCADE;


--
-- Name: daemons daemons_user_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: postgres
--

ALTER TABLE ONLY public.daemons
    ADD CONSTRAINT daemons_user_id_fkey FOREIGN KEY (user_id) REFERENCES public.users(id);


--
-- Name: dependencies dependencies_site_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: postgres
--

ALTER TABLE ONLY public.dependencies
    ADD CONSTRAINT dependencies_site_id_fkey FOREIGN KEY (site_id) REFERENCES public.sites(id) ON DELETE CASCADE;


--
-- Name: dependencies dependencies_snapshot_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: postgres
--

ALTER TABLE ONLY public.dependencies
    ADD CONSTRAINT dependencies_snapshot_id_fkey FOREIGN KEY (snapshot_id) REFERENCES public.snapshots(id) ON DELETE CASCADE;


--
-- Name: dependency_members dependency_members_snapshot_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: postgres
--

ALTER TABLE ONLY public.dependency_members
    ADD CONSTRAINT dependency_members_snapshot_id_fkey FOREIGN KEY (snapshot_id) REFERENCES public.snapshots(id) ON DELETE CASCADE;


--
-- Name: discovery discovery_daemon_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: postgres
--

ALTER TABLE ONLY public.discovery
    ADD CONSTRAINT discovery_daemon_id_fkey FOREIGN KEY (daemon_id) REFERENCES public.daemons(id) ON DELETE CASCADE;


--
-- Name: discovery discovery_site_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: postgres
--

ALTER TABLE ONLY public.discovery
    ADD CONSTRAINT discovery_site_id_fkey FOREIGN KEY (site_id) REFERENCES public.sites(id) ON DELETE CASCADE;


--
-- Name: discovery_subnets discovery_subnets_discovery_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: postgres
--

ALTER TABLE ONLY public.discovery_subnets
    ADD CONSTRAINT discovery_subnets_discovery_id_fkey FOREIGN KEY (discovery_id) REFERENCES public.discovery(id) ON DELETE CASCADE;


--
-- Name: discovery_subnets discovery_subnets_subnet_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: postgres
--

ALTER TABLE ONLY public.discovery_subnets
    ADD CONSTRAINT discovery_subnets_subnet_id_fkey FOREIGN KEY (subnet_id) REFERENCES public.subnets(id) ON DELETE CASCADE;


--
-- Name: discovery_warnings discovery_warnings_credential_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: postgres
--

ALTER TABLE ONLY public.discovery_warnings
    ADD CONSTRAINT discovery_warnings_credential_id_fkey FOREIGN KEY (credential_id) REFERENCES public.credentials(id) ON DELETE SET NULL;


--
-- Name: discovery_warnings discovery_warnings_discovery_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: postgres
--

ALTER TABLE ONLY public.discovery_warnings
    ADD CONSTRAINT discovery_warnings_discovery_id_fkey FOREIGN KEY (discovery_id) REFERENCES public.discovery(id) ON DELETE CASCADE;


--
-- Name: discovery_warnings discovery_warnings_host_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: postgres
--

ALTER TABLE ONLY public.discovery_warnings
    ADD CONSTRAINT discovery_warnings_host_id_fkey FOREIGN KEY (host_id) REFERENCES public.hosts(id) ON DELETE SET NULL;


--
-- Name: discovery_warnings discovery_warnings_remote_host_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: postgres
--

ALTER TABLE ONLY public.discovery_warnings
    ADD CONSTRAINT discovery_warnings_remote_host_id_fkey FOREIGN KEY (remote_host_id) REFERENCES public.hosts(id) ON DELETE SET NULL;


--
-- Name: discovery_warnings discovery_warnings_site_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: postgres
--

ALTER TABLE ONLY public.discovery_warnings
    ADD CONSTRAINT discovery_warnings_site_id_fkey FOREIGN KEY (site_id) REFERENCES public.sites(id) ON DELETE CASCADE;


--
-- Name: discovery_warnings discovery_warnings_subnet_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: postgres
--

ALTER TABLE ONLY public.discovery_warnings
    ADD CONSTRAINT discovery_warnings_subnet_id_fkey FOREIGN KEY (subnet_id) REFERENCES public.subnets(id) ON DELETE SET NULL;


--
-- Name: entity_tags entity_tags_snapshot_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: postgres
--

ALTER TABLE ONLY public.entity_tags
    ADD CONSTRAINT entity_tags_snapshot_id_fkey FOREIGN KEY (snapshot_id) REFERENCES public.snapshots(id) ON DELETE CASCADE;


--
-- Name: entity_tags entity_tags_tag_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: postgres
--

ALTER TABLE ONLY public.entity_tags
    ADD CONSTRAINT entity_tags_tag_id_fkey FOREIGN KEY (tag_id) REFERENCES public.tags(id) ON DELETE CASCADE;


--
-- Name: dependency_members group_bindings_group_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: postgres
--

ALTER TABLE ONLY public.dependency_members
    ADD CONSTRAINT group_bindings_group_id_fkey FOREIGN KEY (dependency_id) REFERENCES public.dependencies(id) ON DELETE CASCADE;


--
-- Name: host_credentials host_credentials_credential_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: postgres
--

ALTER TABLE ONLY public.host_credentials
    ADD CONSTRAINT host_credentials_credential_id_fkey FOREIGN KEY (credential_id) REFERENCES public.credentials(id) ON DELETE CASCADE;


--
-- Name: host_credentials host_credentials_host_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: postgres
--

ALTER TABLE ONLY public.host_credentials
    ADD CONSTRAINT host_credentials_host_id_fkey FOREIGN KEY (host_id) REFERENCES public.hosts(id) ON DELETE CASCADE;


--
-- Name: hosts hosts_first_discovery_fk; Type: FK CONSTRAINT; Schema: public; Owner: postgres
--

ALTER TABLE ONLY public.hosts
    ADD CONSTRAINT hosts_first_discovery_fk FOREIGN KEY (first_discovery_id) REFERENCES public.discovery(id) ON DELETE SET NULL;


--
-- Name: hosts hosts_last_discovery_fk; Type: FK CONSTRAINT; Schema: public; Owner: postgres
--

ALTER TABLE ONLY public.hosts
    ADD CONSTRAINT hosts_last_discovery_fk FOREIGN KEY (last_discovery_id) REFERENCES public.discovery(id) ON DELETE SET NULL;


--
-- Name: hosts hosts_site_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: postgres
--

ALTER TABLE ONLY public.hosts
    ADD CONSTRAINT hosts_site_id_fkey FOREIGN KEY (site_id) REFERENCES public.sites(id) ON DELETE CASCADE;


--
-- Name: hosts hosts_snapshot_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: postgres
--

ALTER TABLE ONLY public.hosts
    ADD CONSTRAINT hosts_snapshot_id_fkey FOREIGN KEY (snapshot_id) REFERENCES public.snapshots(id) ON DELETE CASCADE;


--
-- Name: hosts hosts_virtualization_interface_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: postgres
--

ALTER TABLE ONLY public.hosts
    ADD CONSTRAINT hosts_virtualization_interface_id_fkey FOREIGN KEY (virtualization_interface_id) REFERENCES public.interfaces(id) ON DELETE SET NULL;


--
-- Name: hosts hosts_virtualization_service_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: postgres
--

ALTER TABLE ONLY public.hosts
    ADD CONSTRAINT hosts_virtualization_service_id_fkey FOREIGN KEY (virtualization_service_id) REFERENCES public.services(id) ON DELETE SET NULL;


--
-- Name: interface_neighbor_candidates interface_neighbor_candidates_interface_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: postgres
--

ALTER TABLE ONLY public.interface_neighbor_candidates
    ADD CONSTRAINT interface_neighbor_candidates_interface_id_fkey FOREIGN KEY (interface_id) REFERENCES public.interfaces(id) ON DELETE CASCADE;


--
-- Name: interface_neighbor_candidates interface_neighbor_candidates_site_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: postgres
--

ALTER TABLE ONLY public.interface_neighbor_candidates
    ADD CONSTRAINT interface_neighbor_candidates_site_id_fkey FOREIGN KEY (site_id) REFERENCES public.sites(id) ON DELETE CASCADE;


--
-- Name: interface_neighbor_hosts interface_neighbor_hosts_interface_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: postgres
--

ALTER TABLE ONLY public.interface_neighbor_hosts
    ADD CONSTRAINT interface_neighbor_hosts_interface_id_fkey FOREIGN KEY (interface_id) REFERENCES public.interfaces(id) ON DELETE CASCADE;


--
-- Name: interface_neighbor_hosts interface_neighbor_hosts_neighbor_host_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: postgres
--

ALTER TABLE ONLY public.interface_neighbor_hosts
    ADD CONSTRAINT interface_neighbor_hosts_neighbor_host_id_fkey FOREIGN KEY (neighbor_host_id) REFERENCES public.hosts(id) ON DELETE CASCADE;


--
-- Name: interface_neighbor_hosts interface_neighbor_hosts_site_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: postgres
--

ALTER TABLE ONLY public.interface_neighbor_hosts
    ADD CONSTRAINT interface_neighbor_hosts_site_id_fkey FOREIGN KEY (site_id) REFERENCES public.sites(id) ON DELETE CASCADE;


--
-- Name: interface_neighbor_hosts interface_neighbor_hosts_snapshot_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: postgres
--

ALTER TABLE ONLY public.interface_neighbor_hosts
    ADD CONSTRAINT interface_neighbor_hosts_snapshot_id_fkey FOREIGN KEY (snapshot_id) REFERENCES public.snapshots(id) ON DELETE CASCADE;


--
-- Name: interface_neighbor_interfaces interface_neighbor_interfaces_interface_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: postgres
--

ALTER TABLE ONLY public.interface_neighbor_interfaces
    ADD CONSTRAINT interface_neighbor_interfaces_interface_id_fkey FOREIGN KEY (interface_id) REFERENCES public.interfaces(id) ON DELETE CASCADE;


--
-- Name: interface_neighbor_interfaces interface_neighbor_interfaces_neighbor_interface_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: postgres
--

ALTER TABLE ONLY public.interface_neighbor_interfaces
    ADD CONSTRAINT interface_neighbor_interfaces_neighbor_interface_id_fkey FOREIGN KEY (neighbor_interface_id) REFERENCES public.interfaces(id) ON DELETE CASCADE;


--
-- Name: interface_neighbor_interfaces interface_neighbor_interfaces_site_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: postgres
--

ALTER TABLE ONLY public.interface_neighbor_interfaces
    ADD CONSTRAINT interface_neighbor_interfaces_site_id_fkey FOREIGN KEY (site_id) REFERENCES public.sites(id) ON DELETE CASCADE;


--
-- Name: interface_neighbor_interfaces interface_neighbor_interfaces_snapshot_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: postgres
--

ALTER TABLE ONLY public.interface_neighbor_interfaces
    ADD CONSTRAINT interface_neighbor_interfaces_snapshot_id_fkey FOREIGN KEY (snapshot_id) REFERENCES public.snapshots(id) ON DELETE CASCADE;


--
-- Name: interfaces interfaces_first_discovery_fk; Type: FK CONSTRAINT; Schema: public; Owner: postgres
--

ALTER TABLE ONLY public.interfaces
    ADD CONSTRAINT interfaces_first_discovery_fk FOREIGN KEY (first_discovery_id) REFERENCES public.discovery(id) ON DELETE SET NULL;


--
-- Name: interfaces interfaces_host_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: postgres
--

ALTER TABLE ONLY public.interfaces
    ADD CONSTRAINT interfaces_host_id_fkey FOREIGN KEY (host_id) REFERENCES public.hosts(id) ON DELETE CASCADE;


--
-- Name: interfaces interfaces_ip_address_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: postgres
--

ALTER TABLE ONLY public.interfaces
    ADD CONSTRAINT interfaces_ip_address_id_fkey FOREIGN KEY (ip_address_id) REFERENCES public.ip_addresses(id) ON DELETE SET NULL;


--
-- Name: interfaces interfaces_last_discovery_fk; Type: FK CONSTRAINT; Schema: public; Owner: postgres
--

ALTER TABLE ONLY public.interfaces
    ADD CONSTRAINT interfaces_last_discovery_fk FOREIGN KEY (last_discovery_id) REFERENCES public.discovery(id) ON DELETE SET NULL;


--
-- Name: interfaces interfaces_native_vlan_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: postgres
--

ALTER TABLE ONLY public.interfaces
    ADD CONSTRAINT interfaces_native_vlan_id_fkey FOREIGN KEY (native_vlan_id) REFERENCES public.vlans(id) ON DELETE SET NULL;


--
-- Name: interfaces interfaces_site_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: postgres
--

ALTER TABLE ONLY public.interfaces
    ADD CONSTRAINT interfaces_site_id_fkey FOREIGN KEY (site_id) REFERENCES public.sites(id) ON DELETE CASCADE;


--
-- Name: interfaces interfaces_snapshot_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: postgres
--

ALTER TABLE ONLY public.interfaces
    ADD CONSTRAINT interfaces_snapshot_id_fkey FOREIGN KEY (snapshot_id) REFERENCES public.snapshots(id) ON DELETE CASCADE;


--
-- Name: invites invites_created_by_fkey; Type: FK CONSTRAINT; Schema: public; Owner: postgres
--

ALTER TABLE ONLY public.invites
    ADD CONSTRAINT invites_created_by_fkey FOREIGN KEY (created_by) REFERENCES public.users(id) ON DELETE CASCADE;


--
-- Name: invites invites_organization_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: postgres
--

ALTER TABLE ONLY public.invites
    ADD CONSTRAINT invites_organization_id_fkey FOREIGN KEY (organization_id) REFERENCES public.organizations(id) ON DELETE CASCADE;


--
-- Name: ip_addresses ip_addresses_first_discovery_fk; Type: FK CONSTRAINT; Schema: public; Owner: postgres
--

ALTER TABLE ONLY public.ip_addresses
    ADD CONSTRAINT ip_addresses_first_discovery_fk FOREIGN KEY (first_discovery_id) REFERENCES public.discovery(id) ON DELETE SET NULL;


--
-- Name: ip_addresses ip_addresses_host_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: postgres
--

ALTER TABLE ONLY public.ip_addresses
    ADD CONSTRAINT ip_addresses_host_id_fkey FOREIGN KEY (host_id) REFERENCES public.hosts(id) ON DELETE CASCADE;


--
-- Name: ip_addresses ip_addresses_last_discovery_fk; Type: FK CONSTRAINT; Schema: public; Owner: postgres
--

ALTER TABLE ONLY public.ip_addresses
    ADD CONSTRAINT ip_addresses_last_discovery_fk FOREIGN KEY (last_discovery_id) REFERENCES public.discovery(id) ON DELETE SET NULL;


--
-- Name: ip_addresses ip_addresses_site_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: postgres
--

ALTER TABLE ONLY public.ip_addresses
    ADD CONSTRAINT ip_addresses_site_id_fkey FOREIGN KEY (site_id) REFERENCES public.sites(id) ON DELETE CASCADE;


--
-- Name: ip_addresses ip_addresses_snapshot_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: postgres
--

ALTER TABLE ONLY public.ip_addresses
    ADD CONSTRAINT ip_addresses_snapshot_id_fkey FOREIGN KEY (snapshot_id) REFERENCES public.snapshots(id) ON DELETE CASCADE;


--
-- Name: ip_addresses ip_addresses_subnet_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: postgres
--

ALTER TABLE ONLY public.ip_addresses
    ADD CONSTRAINT ip_addresses_subnet_id_fkey FOREIGN KEY (subnet_id) REFERENCES public.subnets(id) ON DELETE CASCADE;


--
-- Name: servers license_instances_organization_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: postgres
--

ALTER TABLE ONLY public.servers
    ADD CONSTRAINT license_instances_organization_id_fkey FOREIGN KEY (organization_id) REFERENCES public.organizations(id) ON DELETE CASCADE;


--
-- Name: sites organization_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: postgres
--

ALTER TABLE ONLY public.sites
    ADD CONSTRAINT organization_id_fkey FOREIGN KEY (organization_id) REFERENCES public.organizations(id) ON DELETE CASCADE;


--
-- Name: ports ports_first_discovery_fk; Type: FK CONSTRAINT; Schema: public; Owner: postgres
--

ALTER TABLE ONLY public.ports
    ADD CONSTRAINT ports_first_discovery_fk FOREIGN KEY (first_discovery_id) REFERENCES public.discovery(id) ON DELETE SET NULL;


--
-- Name: ports ports_host_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: postgres
--

ALTER TABLE ONLY public.ports
    ADD CONSTRAINT ports_host_id_fkey FOREIGN KEY (host_id) REFERENCES public.hosts(id) ON DELETE CASCADE;


--
-- Name: ports ports_last_discovery_fk; Type: FK CONSTRAINT; Schema: public; Owner: postgres
--

ALTER TABLE ONLY public.ports
    ADD CONSTRAINT ports_last_discovery_fk FOREIGN KEY (last_discovery_id) REFERENCES public.discovery(id) ON DELETE SET NULL;


--
-- Name: ports ports_site_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: postgres
--

ALTER TABLE ONLY public.ports
    ADD CONSTRAINT ports_site_id_fkey FOREIGN KEY (site_id) REFERENCES public.sites(id) ON DELETE CASCADE;


--
-- Name: ports ports_snapshot_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: postgres
--

ALTER TABLE ONLY public.ports
    ADD CONSTRAINT ports_snapshot_id_fkey FOREIGN KEY (snapshot_id) REFERENCES public.snapshots(id) ON DELETE CASCADE;


--
-- Name: services services_first_discovery_fk; Type: FK CONSTRAINT; Schema: public; Owner: postgres
--

ALTER TABLE ONLY public.services
    ADD CONSTRAINT services_first_discovery_fk FOREIGN KEY (first_discovery_id) REFERENCES public.discovery(id) ON DELETE SET NULL;


--
-- Name: services services_host_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: postgres
--

ALTER TABLE ONLY public.services
    ADD CONSTRAINT services_host_id_fkey FOREIGN KEY (host_id) REFERENCES public.hosts(id) ON DELETE CASCADE;


--
-- Name: services services_last_discovery_fk; Type: FK CONSTRAINT; Schema: public; Owner: postgres
--

ALTER TABLE ONLY public.services
    ADD CONSTRAINT services_last_discovery_fk FOREIGN KEY (last_discovery_id) REFERENCES public.discovery(id) ON DELETE SET NULL;


--
-- Name: services services_site_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: postgres
--

ALTER TABLE ONLY public.services
    ADD CONSTRAINT services_site_id_fkey FOREIGN KEY (site_id) REFERENCES public.sites(id) ON DELETE CASCADE;


--
-- Name: services services_snapshot_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: postgres
--

ALTER TABLE ONLY public.services
    ADD CONSTRAINT services_snapshot_id_fkey FOREIGN KEY (snapshot_id) REFERENCES public.snapshots(id) ON DELETE CASCADE;


--
-- Name: services services_virtualization_service_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: postgres
--

ALTER TABLE ONLY public.services
    ADD CONSTRAINT services_virtualization_service_id_fkey FOREIGN KEY (virtualization_service_id) REFERENCES public.services(id) ON DELETE SET NULL;


--
-- Name: shares shares_created_by_fkey; Type: FK CONSTRAINT; Schema: public; Owner: postgres
--

ALTER TABLE ONLY public.shares
    ADD CONSTRAINT shares_created_by_fkey FOREIGN KEY (created_by) REFERENCES public.users(id) ON DELETE CASCADE;


--
-- Name: shares shares_site_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: postgres
--

ALTER TABLE ONLY public.shares
    ADD CONSTRAINT shares_site_id_fkey FOREIGN KEY (site_id) REFERENCES public.sites(id) ON DELETE CASCADE;


--
-- Name: shares shares_topology_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: postgres
--

ALTER TABLE ONLY public.shares
    ADD CONSTRAINT shares_topology_id_fkey FOREIGN KEY (topology_id) REFERENCES public.topologies(id) ON DELETE CASCADE;


--
-- Name: site_assignments site_assignments_api_key_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: postgres
--

ALTER TABLE ONLY public.site_assignments
    ADD CONSTRAINT site_assignments_api_key_id_fkey FOREIGN KEY (api_key_id) REFERENCES public.user_api_keys(id) ON DELETE CASCADE;


--
-- Name: site_assignments site_assignments_invite_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: postgres
--

ALTER TABLE ONLY public.site_assignments
    ADD CONSTRAINT site_assignments_invite_id_fkey FOREIGN KEY (invite_id) REFERENCES public.invites(id) ON DELETE CASCADE;


--
-- Name: site_assignments site_assignments_organization_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: postgres
--

ALTER TABLE ONLY public.site_assignments
    ADD CONSTRAINT site_assignments_organization_id_fkey FOREIGN KEY (organization_id) REFERENCES public.organizations(id) ON DELETE CASCADE;


--
-- Name: site_assignments site_assignments_site_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: postgres
--

ALTER TABLE ONLY public.site_assignments
    ADD CONSTRAINT site_assignments_site_id_fkey FOREIGN KEY (site_id) REFERENCES public.sites(id) ON DELETE CASCADE;


--
-- Name: site_assignments site_assignments_user_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: postgres
--

ALTER TABLE ONLY public.site_assignments
    ADD CONSTRAINT site_assignments_user_id_fkey FOREIGN KEY (user_id) REFERENCES public.users(id) ON DELETE CASCADE;


--
-- Name: site_credentials site_credentials_credential_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: postgres
--

ALTER TABLE ONLY public.site_credentials
    ADD CONSTRAINT site_credentials_credential_id_fkey FOREIGN KEY (credential_id) REFERENCES public.credentials(id) ON DELETE CASCADE;


--
-- Name: site_credentials site_credentials_site_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: postgres
--

ALTER TABLE ONLY public.site_credentials
    ADD CONSTRAINT site_credentials_site_id_fkey FOREIGN KEY (site_id) REFERENCES public.sites(id) ON DELETE CASCADE;


--
-- Name: snapshots snapshots_created_by_user_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: postgres
--

ALTER TABLE ONLY public.snapshots
    ADD CONSTRAINT snapshots_created_by_user_id_fkey FOREIGN KEY (created_by_user_id) REFERENCES public.users(id) ON DELETE SET NULL;


--
-- Name: snapshots snapshots_site_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: postgres
--

ALTER TABLE ONLY public.snapshots
    ADD CONSTRAINT snapshots_site_id_fkey FOREIGN KEY (site_id) REFERENCES public.sites(id) ON DELETE CASCADE;


--
-- Name: subnet_vlans subnet_vlans_snapshot_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: postgres
--

ALTER TABLE ONLY public.subnet_vlans
    ADD CONSTRAINT subnet_vlans_snapshot_id_fkey FOREIGN KEY (snapshot_id) REFERENCES public.snapshots(id) ON DELETE CASCADE;


--
-- Name: subnet_vlans subnet_vlans_subnet_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: postgres
--

ALTER TABLE ONLY public.subnet_vlans
    ADD CONSTRAINT subnet_vlans_subnet_id_fkey FOREIGN KEY (subnet_id) REFERENCES public.subnets(id) ON DELETE CASCADE;


--
-- Name: subnet_vlans subnet_vlans_vlan_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: postgres
--

ALTER TABLE ONLY public.subnet_vlans
    ADD CONSTRAINT subnet_vlans_vlan_id_fkey FOREIGN KEY (vlan_id) REFERENCES public.vlans(id) ON DELETE CASCADE;


--
-- Name: subnets subnets_first_discovery_fk; Type: FK CONSTRAINT; Schema: public; Owner: postgres
--

ALTER TABLE ONLY public.subnets
    ADD CONSTRAINT subnets_first_discovery_fk FOREIGN KEY (first_discovery_id) REFERENCES public.discovery(id) ON DELETE SET NULL;


--
-- Name: subnets subnets_last_discovery_fk; Type: FK CONSTRAINT; Schema: public; Owner: postgres
--

ALTER TABLE ONLY public.subnets
    ADD CONSTRAINT subnets_last_discovery_fk FOREIGN KEY (last_discovery_id) REFERENCES public.discovery(id) ON DELETE SET NULL;


--
-- Name: subnets subnets_site_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: postgres
--

ALTER TABLE ONLY public.subnets
    ADD CONSTRAINT subnets_site_id_fkey FOREIGN KEY (site_id) REFERENCES public.sites(id) ON DELETE CASCADE;


--
-- Name: subnets subnets_snapshot_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: postgres
--

ALTER TABLE ONLY public.subnets
    ADD CONSTRAINT subnets_snapshot_id_fkey FOREIGN KEY (snapshot_id) REFERENCES public.snapshots(id) ON DELETE CASCADE;


--
-- Name: subnets subnets_virtualization_service_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: postgres
--

ALTER TABLE ONLY public.subnets
    ADD CONSTRAINT subnets_virtualization_service_id_fkey FOREIGN KEY (virtualization_service_id) REFERENCES public.services(id) ON DELETE SET NULL;


--
-- Name: tag_groups tag_groups_organization_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: postgres
--

ALTER TABLE ONLY public.tag_groups
    ADD CONSTRAINT tag_groups_organization_id_fkey FOREIGN KEY (organization_id) REFERENCES public.organizations(id) ON DELETE CASCADE;


--
-- Name: tags tags_organization_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: postgres
--

ALTER TABLE ONLY public.tags
    ADD CONSTRAINT tags_organization_id_fkey FOREIGN KEY (organization_id) REFERENCES public.organizations(id) ON DELETE CASCADE;


--
-- Name: tags tags_snapshot_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: postgres
--

ALTER TABLE ONLY public.tags
    ADD CONSTRAINT tags_snapshot_id_fkey FOREIGN KEY (snapshot_id) REFERENCES public.snapshots(id) ON DELETE CASCADE;


--
-- Name: tags tags_tag_group_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: postgres
--

ALTER TABLE ONLY public.tags
    ADD CONSTRAINT tags_tag_group_id_fkey FOREIGN KEY (tag_group_id) REFERENCES public.tag_groups(id) ON DELETE SET NULL;


--
-- Name: terms_acceptances terms_acceptances_organization_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: postgres
--

ALTER TABLE ONLY public.terms_acceptances
    ADD CONSTRAINT terms_acceptances_organization_id_fkey FOREIGN KEY (organization_id) REFERENCES public.organizations(id) ON DELETE SET NULL;


--
-- Name: terms_acceptances terms_acceptances_user_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: postgres
--

ALTER TABLE ONLY public.terms_acceptances
    ADD CONSTRAINT terms_acceptances_user_id_fkey FOREIGN KEY (user_id) REFERENCES public.users(id) ON DELETE SET NULL;


--
-- Name: topologies topologies_site_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: postgres
--

ALTER TABLE ONLY public.topologies
    ADD CONSTRAINT topologies_site_id_fkey FOREIGN KEY (site_id) REFERENCES public.sites(id) ON DELETE CASCADE;


--
-- Name: user_api_keys user_api_keys_organization_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: postgres
--

ALTER TABLE ONLY public.user_api_keys
    ADD CONSTRAINT user_api_keys_organization_id_fkey FOREIGN KEY (organization_id) REFERENCES public.organizations(id) ON DELETE CASCADE;


--
-- Name: user_api_keys user_api_keys_user_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: postgres
--

ALTER TABLE ONLY public.user_api_keys
    ADD CONSTRAINT user_api_keys_user_id_fkey FOREIGN KEY (user_id) REFERENCES public.users(id) ON DELETE CASCADE;


--
-- Name: users users_organization_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: postgres
--

ALTER TABLE ONLY public.users
    ADD CONSTRAINT users_organization_id_fkey FOREIGN KEY (organization_id) REFERENCES public.organizations(id) ON DELETE CASCADE;


--
-- Name: vlans vlans_first_discovery_fk; Type: FK CONSTRAINT; Schema: public; Owner: postgres
--

ALTER TABLE ONLY public.vlans
    ADD CONSTRAINT vlans_first_discovery_fk FOREIGN KEY (first_discovery_id) REFERENCES public.discovery(id) ON DELETE SET NULL;


--
-- Name: vlans vlans_last_discovery_fk; Type: FK CONSTRAINT; Schema: public; Owner: postgres
--

ALTER TABLE ONLY public.vlans
    ADD CONSTRAINT vlans_last_discovery_fk FOREIGN KEY (last_discovery_id) REFERENCES public.discovery(id) ON DELETE SET NULL;


--
-- Name: vlans vlans_site_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: postgres
--

ALTER TABLE ONLY public.vlans
    ADD CONSTRAINT vlans_site_id_fkey FOREIGN KEY (site_id) REFERENCES public.sites(id) ON DELETE CASCADE;


--
-- Name: vlans vlans_snapshot_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: postgres
--

ALTER TABLE ONLY public.vlans
    ADD CONSTRAINT vlans_snapshot_id_fkey FOREIGN KEY (snapshot_id) REFERENCES public.snapshots(id) ON DELETE CASCADE;


--
-- PostgreSQL database dump complete
--

\unrestrict TUpnkLrxD6QaUbjuV6kYJW9vCMYQu0lx0pf3nTIFJcpcaaF0tCSEquO1KKlXMqb

