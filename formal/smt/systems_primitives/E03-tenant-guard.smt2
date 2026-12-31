; Capability guard refuses other tenant; authenticity of principal is external assumption.
(set-option :timeout 10000)
(declare-const principalTenant Int)
(declare-const resourceTenant Int)
(declare-const permit Bool)
(declare-const authenticated Bool)
(assert (= permit (and authenticated (= principalTenant resourceTenant))))
(assert  (not (=> permit (and authenticated (= principalTenant resourceTenant)))))
(check-sat)
