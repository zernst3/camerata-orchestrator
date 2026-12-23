-- Banks send longer references now.
select change_type('invoices', 'reference', 'text');
